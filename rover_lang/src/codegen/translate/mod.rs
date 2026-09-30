use cranelift::{codegen::ir::{AbiParam, InstBuilder, Value}, frontend::{FunctionBuilder, Variable}, jit::JITModule, module::{DataDescription, Linkage, Module}};
use index_vec::IndexVec;

mod builtins;

use crate::{VariableRef, codegen::type_lowering::{BOOLEAN, INTEGRAL, lower_type}, tst};
use crate::{Dim, LocalVarKey};

use super::CodegenContext;

impl CodegenContext {
    fn translate(&mut self, program: &tst::Program) {
        for function in &program.functions {
            self.translate_fn(function);
        }

        let id = self.module.declare_function("main", Linkage::Export, &self.ctx.func.signature).unwrap();

        self.module.define_function(id, &mut self.ctx).unwrap();
        self.module.clear_context(&mut self.ctx);
        self.module.finalize_definitions().unwrap();
        let code_ptr = self.module.get_finalized_function(id);
        let code_fn = unsafe { std::mem::transmute::<_, fn() -> ()>(code_ptr) };
        code_fn();
    }

    fn translate_fn(&mut self, function: &tst::FuncDef) {
        let arg_abi_ty = function.args.iter().map(|(_name, arg_ty)| lower_type(arg_ty).map(AbiParam::new)).collect::<Vec<_>>();
        self.ctx.func.signature.params.extend(arg_abi_ty.iter().flatten());
        if let Some(ty) = lower_type(&function.ret_type) {
            self.ctx.func.signature.returns.push(AbiParam::new(ty));
        }
        let mut builder = FunctionBuilder::new(&mut self.ctx.func, &mut self.builder_context);
        let entry_block = builder.create_block();
        builder.append_block_params_for_function_params(entry_block);
        builder.switch_to_block(entry_block);
        builder.seal_block(entry_block);

        let local_vars = function.locals.iter().map(|ty| {
            lower_type(ty).map(|ty| builder.declare_var(ty))
        }).collect::<IndexVec<_, _>>();

        // Assign the block parameters to the variables
        let num_args = builder.block_params(entry_block).len();
        for (arg_idx, &var) in (0..num_args).zip(local_vars.iter().flatten()) {
            let val = builder.block_params(entry_block)[arg_idx];
            builder.def_var(var, val);
        }

        let mut trans = FunctionTranslator {
            local_vars,
            builder,
            module: &mut self.module,
            data_description: &mut self.data_description,
        };

        for stmt in &function.body {
            trans.translate_stmt(stmt);
        }

        trans.builder.ins().return_(&[]);

        let frontend_config = trans.module.target_config();
        trans.builder.finalize(frontend_config);

        // todo!("Return")
    }
}

pub struct FunctionTranslator<'a> {
    local_vars: IndexVec<LocalVarKey, Option<Variable>>,
    builder: FunctionBuilder<'a>,
    module: &'a mut JITModule,
    data_description: &'a mut DataDescription,
}

impl<'a> FunctionTranslator<'a> {
    pub fn translate_stmt(&mut self, stmt: &tst::Statement) {
        match stmt {
            tst::Statement::Void(expr) => { self.translate_expr(expr); },
            tst::Statement::VarDef(var_def) => todo!(),
            tst::Statement::Assign(assign) => todo!(),
            tst::Statement::ForLoop(for_loop) => todo!(),
            tst::Statement::WhileLoop(while_loop) => todo!(),
            tst::Statement::IfStmt(if_stmt) => todo!(),
            tst::Statement::Ret(expression) => todo!(),
            tst::Statement::Empty => todo!(),
        }
    }

    pub fn translate_expr(&mut self, expr: &tst::Expression) -> Value {
        match &expr.body {
            tst::ExpressionBody::Literal(literal) => self.translate_lit(literal),
            tst::ExpressionBody::Indexed(indexed) => todo!(),
            tst::ExpressionBody::Ident(variable_ref) => self.translate_ident(*variable_ref),
            tst::ExpressionBody::Call(call) => self.translate_call(call),
            tst::ExpressionBody::Range(expression, expression1) => todo!(),
        }
    }

    fn translate_lit(&mut self, lit: &tst::Literal) -> Value {
        match lit {
            &tst::Literal::Int(i) => self.builder.ins().iconst(INTEGRAL, i),
            &tst::Literal::Float(f) => self.builder.ins().f64const(f),
            tst::Literal::String(s) => {
                let data_id = self.module.declare_data("StringLiteral", Linkage::Local, false, false).unwrap();
                self.data_description.define(s.clone().into_bytes().into_boxed_slice());
                self.module.define_data(data_id, &self.data_description).unwrap();
                let global = self.module.declare_data_in_func(data_id, &mut self.builder.func);
                let pointer = self.module.target_config().pointer_type();
                self.builder.ins().symbol_value(pointer, global)
            },
            tst::Literal::Array(expressions) => todo!(),
            &tst::Literal::Boolean(b) => self.builder.ins().iconst(BOOLEAN, if b { 1 } else { 0 }),
        }
    }

    fn translate_ident(&mut self, variable_ref: VariableRef) -> Value {
        match variable_ref {
            VariableRef::Local(local_var_key) => {
                let variable = self.local_vars[local_var_key].unwrap();
                self.builder.use_var(variable)
            },
            VariableRef::Global(global_var_key) => todo!(),
            VariableRef::Dim(dim) => todo!(),
        }
    }

    fn translate_call(&mut self, call: &tst::Call) -> Value {
        match &call.func {
            tst::Child::Builtin(builtin) => self.translate_builtin(*builtin, &call.args),
            tst::Child::Contract(contract_key) => todo!(),
            tst::Child::Program(child_fn_key) => todo!(),
        }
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
