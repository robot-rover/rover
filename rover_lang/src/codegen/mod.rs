use cranelift::{
    codegen::ir::FuncRef,
    jit::{JITBuilder, JITModule},
    module::{DataDescription, FuncId, Linkage, Module},
    prelude::*,
};
use hashbrown::HashMap;
use index_vec::IndexVec;
use serde::{Deserialize, Serialize};

use crate::{
    ContractKey, ProgramFnKey, builtins::Builtin, codegen::{runtime::{Runtime, RuntimeCache}, type_lowering::lower_type}, tst::{self, ProgramFnCall},
};

mod ir;
mod runtime;
mod type_lowering;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum MonoContract {
    Builtin(Builtin),
    FuncRef(FuncRef),
}
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MonoCall {
    pfc: ProgramFnCall,
    contracts: IndexVec<ContractKey, MonoContract>,
}

pub struct CodegenContext<'a> {
    builder_context: FunctionBuilderContext,
    ctx: codegen::Context,
    data_description: DataDescription,
    module: JITModule,
    function_ids: IndexVec<ir::FunctionKey, FuncId>,
    runtime_ids: RuntimeCache<FuncId>,
    program: &'a ir::Program,
}

impl<'a> CodegenContext<'a> {
    pub fn new(runtime: Runtime, program: &'a ir::Program) -> Self {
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

        let function_ids = program.functions.iter().map(|f| {
            let signature = translate_fn_signature(f, &mut module);
             self.module
                .declare_function(f.name.as_str(), Linkage::Local, &signature)
                .unwrap()
        }).collect();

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

    pub fn translate(&mut self, main_id: ir::FunctionKey) -> unsafe fn() {
        let main_cl_id = todo!();

        self.module.clear_context(&mut self.ctx);
        self.module.finalize_definitions().unwrap();

        let code_ptr = self.module.get_finalized_function(main_cl_id);
        let code_fn = unsafe { std::mem::transmute::<_, unsafe fn() -> ()>(code_ptr) };
        code_fn
    }
}

pub fn translate_fn_signature(
    func: &ir::Function,
    module: &mut impl Module,
) -> Signature {
    // TODO: switch this back to using a shared signature?
    let mut signature = module.make_signature();

    // TODO: switch calling conv to fast?

    signature.params = func
        .args
        .iter()
        .map(|(_name, arg_ty)| lower_type(&func.types[arg_ty]).map(AbiParam::new))
        .flatten()
        .collect();
    signature.returns = lower_type(&func.ret_type)
        .into_iter()
        .map(AbiParam::new)
        .collect();

    signature
}

#[cfg(test)]
mod tests {
    use std::{
        ffi::{CStr, c_char, c_int},
        sync::Mutex,
    };

    use crate::{
        check_program,
        codegen::{
            CodegenContext,
            ir::translate::IrBuilder,
            runtime::{Runtime, RuntimeFn},
        },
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
        let test_name = format!("codegen-ir-{}", file_name.replace("/", "-"));
        let test_desc = format!("codegen ir test for {}", file_name);

        let lexer = lexer::Lexer::new(file_contents);

        let tree = grammar::ProgramParser::new().parse(lexer).unwrap();
        let typed_tree = check_program(&tree);

        // let mut runtime = Runtime::new();
        // runtime.fn_ptrs[RuntimeFn::Puts] = test_puts as *const u8;
        // let mut context = CodegenContext::new(runtime, &typed_tree);
        // let f = context.translate(main_key);
        // TEST_STDOUT.lock().unwrap().clear();
        // unsafe { f() };
        // let result = std::mem::take(&mut *TEST_STDOUT.lock().unwrap());
        //
        // let result_string = String::from_utf8(result).unwrap();

        let tst_main_key = typed_tree
            .functions
            .iter_enumerated()
            .filter(|(k, f)| &f.name == "main")
            .next()
            .unwrap()
            .0;

        let mut builder = IrBuilder::new(&typed_tree);
        let ir_main_key = builder.translate(tst_main_key);
        let ir_functions = builder.finish();

        insta::assert_yaml_snapshot!(test_name, ir_functions, &test_desc);
    }

    test_foreach!(sample_test, codegen);
}
