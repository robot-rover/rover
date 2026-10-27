use cranelift_codegen::{
    Context,
    ir::{AbiParam, Signature},
    settings::{self, Configurable},
};
use cranelift_frontend::FunctionBuilderContext;
use cranelift_jit::{JITBuilder, JITModule};
use cranelift_module::{DataDescription, FuncId, Linkage, Module};

use index_vec::IndexVec;

use crate::{
    codegen::runtime::{Runtime, RuntimeCache},
    indices::FunctionKey,
};

mod backend;
pub mod ir;
pub mod runtime;
mod type_lowering;

pub struct CodegenContext<'a> {
    builder_context: FunctionBuilderContext,
    ctx: Context,
    data_description: DataDescription,
    module: JITModule,
    function_ids: IndexVec<FunctionKey, FuncId>,
    runtime_ids: RuntimeCache<FuncId>,
    program: &'a ir::Program,
}

impl<'a> CodegenContext<'a> {
    pub fn new(runtime: Runtime, program: &'a ir::Program) -> Self {
        let mut flag_builder = settings::builder();
        flag_builder.set("use_colocated_libcalls", "false").unwrap();
        flag_builder.set("is_pic", "false").unwrap();
        let isa_builder = cranelift_native::builder().unwrap_or_else(|msg| {
            panic!("host machine is not supported: {}", msg);
        });
        let isa = isa_builder
            .finish(settings::Flags::new(flag_builder))
            .unwrap();
        let mut builder = JITBuilder::with_isa(isa, cranelift_module::default_libcall_names());
        builder.symbols(runtime.symbols());
        let mut module = JITModule::new(builder);

        let function_ids = program
            .functions
            .iter()
            .map(|f| {
                let signature = translate_fn_signature(f, &mut module);
                module
                    .declare_function(f.name.as_str(), Linkage::Local, &signature)
                    .unwrap()
            })
            .collect();

        Self {
            builder_context: FunctionBuilderContext::new(),
            ctx: module.make_context(),
            data_description: DataDescription::new(),
            module,
            runtime_ids: RuntimeCache::default(),
            program,
            function_ids,
        }
    }

    pub fn compile(&mut self, main_id: FunctionKey) -> unsafe fn() {
        let main_cl_id = self.function_ids[main_id];

        for func_id in self.program.functions.indices() {
            self.compile_fn(func_id);
        }

        self.module.clear_context(&mut self.ctx);
        self.module.finalize_definitions().unwrap();

        let code_ptr = self.module.get_finalized_function(main_cl_id);
        let code_fn = unsafe { std::mem::transmute::<_, unsafe fn() -> ()>(code_ptr) };
        code_fn
    }
}

pub fn translate_fn_signature(func: &ir::Function, module: &mut impl Module) -> Signature {
    // TODO: switch this back to using a shared signature?
    let mut signature = module.make_signature();

    // TODO: switch calling conv to fast?
    let pointer_type = module.target_config().pointer_type();

    signature.params = func
        .args
        .iter()
        .map(|(_name, arg_ty)| func.types[*arg_ty].to_abi_param(pointer_type))
        .flatten()
        .collect();
    if func.types[func.ret_type].needs_slot() {
        signature.params.push(AbiParam::new(pointer_type));
    }

    signature.returns = func.types[func.ret_type]
        .to_abi_param(pointer_type)
        .into_iter()
        .collect();

    dbg!(signature)
}

#[cfg(test)]
mod tests {
    use std::{
        ffi::{CStr, c_char, c_int},
        sync::Mutex,
    };

    use crate::{
        CodegenContext, Runtime, check_program,
        codegen::{ir::translate::IrBuilder, runtime::RuntimeFn},
        lexer,
        parser::grammar,
        test_foreach,
    };

    static TEST_STDOUT: Mutex<Vec<u8>> = Mutex::new(Vec::new());

    extern "C" fn test_puts(s: *const c_char) -> c_int {
        let mut stdout = TEST_STDOUT.lock().unwrap();
        let c_string = unsafe { CStr::from_ptr(s) };
        stdout.extend_from_slice(c_string.to_bytes());
        stdout.push(b'\n');

        0
    }

    fn sample_test(file_name: &str, file_contents: &str) {
        let test_name = format!("codegen-run-{}", file_name.replace("/", "-"));
        let test_desc = format!("codegen run test for {}", file_name);

        let lexer = lexer::Lexer::new(file_contents);

        let tree = grammar::ProgramParser::new().parse(lexer).unwrap();
        let typed_tree = check_program(&tree);

        let tst_main_key = typed_tree
            .functions
            .iter_enumerated()
            .filter(|(_k, f)| &f.name == "main")
            .next()
            .unwrap()
            .0;

        let mut builder = IrBuilder::new(&typed_tree);
        let ir_main_key = builder.translate(tst_main_key);
        let ir_functions = builder.finish();

        let mut runtime = Runtime::new();
        runtime.fn_ptrs[RuntimeFn::Puts] = test_puts as *const u8;
        let mut context = CodegenContext::new(runtime, &ir_functions);
        let f = context.compile(ir_main_key);

        TEST_STDOUT.lock().unwrap().clear();
        unsafe { f() };
        let result = std::mem::take(&mut *TEST_STDOUT.lock().unwrap());
        let result_string = String::from_utf8(result).unwrap();

        insta::assert_snapshot!(test_name, result_string, &test_desc);
    }

    test_foreach!(sample_test);
}
