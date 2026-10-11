use cranelift::{
    jit::{JITBuilder, JITModule},
    module::{DataDescription, FuncId, Linkage, Module},
    prelude::*,
};
use index_vec::IndexVec;

use crate::{
    ProgramFnKey,
    codegen::runtime::{Runtime, RuntimeCache},
    tst,
};

pub mod runtime;
mod translate;
mod type_lowering;

pub struct CodegenContext {
    builder_context: FunctionBuilderContext,
    ctx: codegen::Context,
    data_description: DataDescription,
    module: JITModule,
    function_ids: IndexVec<ProgramFnKey, FuncId>,
    runtime_ids: RuntimeCache<FuncId>,
}

impl CodegenContext {
    pub fn new(runtime: Runtime) -> Self {
        let mut flag_builder = settings::builder();
        flag_builder.set("use_colocated_libcalls", "false").unwrap();
        flag_builder.set("is_pic", "false").unwrap();
        let isa_builder = cranelift::native::builder().unwrap_or_else(|msg| {
            panic!("host machine is not supported: {}", msg);
        });
        let isa = isa_builder
            .finish(settings::Flags::new(flag_builder))
            .unwrap();
        let mut builder = JITBuilder::with_isa(isa, cranelift::module::default_libcall_names());
        builder.symbols(runtime.symbols());
        let module = JITModule::new(builder);
        Self {
            builder_context: FunctionBuilderContext::new(),
            ctx: module.make_context(),
            data_description: DataDescription::new(),
            module,
            function_ids: IndexVec::new(),
            runtime_ids: RuntimeCache::default(),
        }
    }

    pub fn translate(&mut self, program: &tst::Program) -> unsafe fn() {
        let mut main_id = None;
        self.function_ids = program
            .functions
            .iter()
            .map(|f| {
                let is_main = &f.name == "main";
                let linkage = if is_main {
                    Linkage::Export
                } else {
                    Linkage::Local
                };
                self.translate_fn_signature(f);
                let id = self
                    .module
                    .declare_function(f.name.as_str(), linkage, &self.ctx.func.signature)
                    .unwrap();
                if is_main {
                    main_id = Some(id)
                }
                id
            })
            .collect();

        for (func_id, function) in program.functions.iter_enumerated() {
            self.translate_fn(function);
            println!("{}", self.ctx.func.display());
            self.module
                .define_function(self.function_ids[func_id], &mut self.ctx)
                .unwrap();
        }

        self.module.clear_context(&mut self.ctx);
        self.module.finalize_definitions().unwrap();

        let code_ptr = self.module.get_finalized_function(main_id.unwrap());
        let code_fn = unsafe { std::mem::transmute::<_, unsafe fn() -> ()>(code_ptr) };
        code_fn
    }
}

#[cfg(test)]
mod tests {
    use std::{ffi::{CStr, c_char, c_int}, sync::Mutex};

    use crate::{check_program, codegen::{CodegenContext, runtime::{Runtime, RuntimeFn}}, lexer, parser::grammar, test_foreach};

    static TEST_STDOUT: Mutex<Vec<u8>> = Mutex::new(Vec::new());

    extern "C" fn test_puts(s: *const c_char) -> c_int {
        let mut stdout = TEST_STDOUT.lock().unwrap();
        let c_string = unsafe { CStr::from_ptr(s) };
        stdout.extend_from_slice(c_string.to_bytes());
        stdout.push(b'\n');

        0
    }

    fn sample_test(file_name: &str, file_contents: &str) {
        let test_name = format!("codegen-{}", file_name.replace("/", "-"));
        let test_desc = format!("codegen test for {}", file_name);

        let lexer = lexer::Lexer::new(file_contents);

        let tree = grammar::ProgramParser::new().parse(lexer).unwrap();
        let typed_tree = check_program(&tree);

        let mut runtime = Runtime::new();
        runtime.fn_ptrs[RuntimeFn::Puts] = test_puts as *const u8;
        let mut context = CodegenContext::new(runtime);
        let f = context.translate(&typed_tree);
        TEST_STDOUT.lock().unwrap().clear();
        unsafe { f() };
        let result = std::mem::take(&mut *TEST_STDOUT.lock().unwrap());

        let result_string = String::from_utf8(result).unwrap();

        insta::assert_snapshot!(test_name, result_string, &test_desc);
    }

    test_foreach!(sample_test, codegen);
}
