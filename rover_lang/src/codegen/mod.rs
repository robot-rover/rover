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

mod runtime;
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
    pub fn new() -> Self {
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
        let runtime = Runtime::new();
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

    pub fn translate(&mut self, program: &tst::Program) -> fn() {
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
        let code_fn = unsafe { std::mem::transmute::<_, fn() -> ()>(code_ptr) };
        code_fn
    }
}

#[cfg(test)]
mod tests {
    use crate::{check_program, codegen::CodegenContext, lexer, parser::grammar, test_foreach};

    fn sample_test(file_name: &str, file_contents: &str) {
        let test_name = format!("codegen-{}", file_name.replace("/", "-"));
        let test_desc = format!("codegen test for {}", file_name);

        let lexer = lexer::Lexer::new(file_contents);

        let tree = grammar::ProgramParser::new().parse(lexer).unwrap();
        let typed_tree = check_program(&tree);

        let mut context = CodegenContext::new();
        context.translate(&typed_tree);
    }

    test_foreach!(sample_test, codegen);
}
