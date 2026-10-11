use std::assert_matches;
use std::ffi::CString;

use cranelift::{
    codegen::ir::{AbiParam, FuncRef, InstBuilder, Value},
    frontend::{FunctionBuilder, Variable},
    jit::JITModule,
    module::{DataDescription, FuncId, Module},
};
use index_vec::IndexVec;

mod builtins;

use crate::LocalVarKey;
use crate::{
    VariableRef,
    codegen::{
        runtime::RuntimeCache,
        type_lowering::{BOOLEAN, INTEGRAL, lower_type},
    },
    parser::ast::AssignType,
    tst::{self, ChildFnKey},
};

use super::CodegenContext;

pub struct FunctionTranslator<'a> {
    function: &'a tst::FuncDef,
    local_vars: IndexVec<LocalVarKey, Option<Variable>>,
    builder: FunctionBuilder<'a>,
    module: &'a mut JITModule,
    data_description: &'a mut DataDescription,
    function_ids: IndexVec<ChildFnKey, FuncRef>,
    runtime_ids: &'a mut RuntimeCache<FuncId>,
    runtime_local_ids: RuntimeCache<FuncRef>,
}

impl CodegenContext {
    pub fn translate_fn_signature(&mut self, function: &tst::FuncDef) {
        self.module.clear_signature(&mut self.ctx.func.signature);

        // TODO: switch calling conv to fast?

        let arg_abi_ty = function
            .args
            .iter()
            .map(|(_name, arg_ty)| lower_type(arg_ty).map(AbiParam::new))
            .collect::<Vec<_>>();
        self.ctx
            .func
            .signature
            .params
            .extend(arg_abi_ty.iter().flatten());
        if let Some(ty) = lower_type(&function.ret_type) {
            self.ctx.func.signature.returns.push(AbiParam::new(ty));
        }
    }

    pub fn translate_fn(&mut self, function: &tst::FuncDef) {
        self.module.clear_context(&mut self.ctx);

        self.translate_fn_signature(function);
        let mut builder = FunctionBuilder::new(&mut self.ctx.func, &mut self.builder_context);
        let entry_block = builder.create_block();
        builder.append_block_params_for_function_params(entry_block);
        builder.switch_to_block(entry_block);
        builder.seal_block(entry_block);

        let local_vars = function
            .locals
            .iter()
            .map(|ty| lower_type(ty).map(|ty| builder.declare_var(ty)))
            .collect::<IndexVec<_, _>>();

        // Assign the block parameters to the variables
        let num_args = builder.block_params(entry_block).len();
        for (arg_idx, &var) in (0..num_args).zip(local_vars.iter().flatten()) {
            let val = builder.block_params(entry_block)[arg_idx];
            builder.def_var(var, val);
        }

        let function_ids = function
            .callees
            .iter()
            .map(|pfc| {
                let id = self.function_ids[pfc.key];
                self.module.declare_func_in_func(id, builder.func)
            })
            .collect();

        let mut trans = FunctionTranslator {
            function,
            local_vars,
            builder,
            module: &mut self.module,
            data_description: &mut self.data_description,
            function_ids,
            runtime_ids: &mut self.runtime_ids,
            runtime_local_ids: RuntimeCache::default(),
        };

        let terminal = function.body.iter().any(|stmt| trans.translate_stmt(stmt));

        // TODO: better checking of return validity in tst
        if !terminal {
            trans.builder.ins().return_(&[]);
        }

        let frontend_config = trans.module.target_config();
        trans.builder.finalize(frontend_config);
    }
}

impl<'a> FunctionTranslator<'a> {
    pub fn translate_stmts(&mut self, stmts: &[tst::Statement]) -> bool {
        stmts.iter().any(|stmt| self.translate_stmt(stmt))
    }

    fn translate_stmt(&mut self, stmt: &tst::Statement) -> bool {
        match stmt {
            tst::Statement::Void(expr) => {
                self.translate_expr(expr);
            }
            tst::Statement::VarDef(var_def) => self.translate_var_def(var_def),
            tst::Statement::Assign(assign) => self.translate_assign(assign),
            tst::Statement::ForLoop(_for_loop) => todo!(),
            tst::Statement::WhileLoop(while_loop) => self.translate_while(while_loop),
            tst::Statement::IfStmt(if_stmt) => self.translate_if(if_stmt),
            tst::Statement::Ret(expression) => {
                self.translate_ret(expression);
                return true;
            }
            tst::Statement::Empty => {}
        }

        false
    }

    fn translate_expr(&mut self, expr: &tst::Expression) -> Value {
        match &expr.body {
            tst::ExpressionBody::Literal(literal) => self.translate_lit(literal),
            tst::ExpressionBody::Indexed(_indexed) => todo!(),
            tst::ExpressionBody::Ident(variable_ref) => self.translate_ident(*variable_ref),
            tst::ExpressionBody::Call(call) => self.translate_call(call),
            tst::ExpressionBody::Range(_expression, _expression1) => todo!(),
        }
    }

    fn translate_lit(&mut self, lit: &tst::Literal) -> Value {
        match lit {
            &tst::Literal::Int(i) => self.builder.ins().iconst(INTEGRAL, i),
            &tst::Literal::Float(f) => self.builder.ins().f64const(f),
            tst::Literal::String(s) => {
                let data_id = self.module.declare_anonymous_data(false, false).unwrap();
                self.data_description.define(
                    CString::new(s.as_str())
                        .unwrap()
                        .into_bytes_with_nul()
                        .into_boxed_slice(),
                );
                self.module
                    .define_data(data_id, &self.data_description)
                    .unwrap();
                self.data_description.clear();
                let global = self
                    .module
                    .declare_data_in_func(data_id, &mut self.builder.func);
                let pointer = self.module.target_config().pointer_type();
                self.builder.ins().symbol_value(pointer, global)
            }
            tst::Literal::Array(_expressions) => todo!(),
            &tst::Literal::Boolean(b) => self.builder.ins().iconst(BOOLEAN, if b { 1 } else { 0 }),
        }
    }

    fn translate_ident(&mut self, variable_ref: VariableRef) -> Value {
        match variable_ref {
            VariableRef::Local(local_var_key) => {
                let variable = self.local_vars[local_var_key].unwrap();
                self.builder.use_var(variable)
            }
            VariableRef::Global(_global_var_key) => todo!(),
            VariableRef::Dim(_dim) => todo!(),
        }
    }

    fn translate_call(&mut self, call: &tst::Call) -> Value {
        match call.func {
            tst::Child::Builtin(builtin) => self.translate_builtin(builtin, &call.args),
            tst::Child::Contract(_contract_key) => todo!(),
            tst::Child::Program(child_fn_key) => {
                self.translate_local_call(child_fn_key, &call.args)
            }
        }
    }

    fn translate_var_def(&mut self, var_def: &tst::VarDef) {
        let var = self.local_vars[var_def.slot].unwrap();
        let val = self.translate_expr(&var_def.value);
        self.builder.def_var(var, val);
    }

    fn translate_assign(&mut self, assign: &tst::Assign) {
        let val = self.translate_expr(&assign.value);

        assert_matches!(assign.typ, AssignType::Assign);
        if let &tst::ExpressionBody::Ident(VariableRef::Local(key)) = &assign.target.body {
            self.builder.def_var(self.local_vars[key].unwrap(), val)
        } else {
            unimplemented!("Only simple assignment is implemented");
        }
    }

    fn translate_if(&mut self, if_stmt: &tst::IfStmt) {
        let then_block = self.builder.create_block();
        let else_block = self.builder.create_block();
        let merge_block = self.builder.create_block();

        let cond_val = self.translate_expr(&if_stmt.cond);
        self.builder
            .ins()
            .brif(cond_val, then_block, &[], else_block, &[]);

        self.builder.switch_to_block(then_block);
        self.builder.seal_block(then_block);
        if !self.translate_stmts(&if_stmt.body) {
            self.builder.ins().jump(merge_block, &[]);
        }

        self.builder.switch_to_block(else_block);
        self.builder.seal_block(else_block);
        if !self.translate_stmts(&if_stmt.else_body) {
            self.builder.ins().jump(merge_block, &[]);
        }

        self.builder.switch_to_block(merge_block);
        self.builder.seal_block(merge_block)
    }

    fn translate_while(&mut self, while_loop: &tst::WhileLoop) {
        let header_block = self.builder.create_block();
        let body_block = self.builder.create_block();
        let end_block = self.builder.create_block();

        self.builder.ins().jump(header_block, &[]);
        self.builder.switch_to_block(header_block);

        let cond_val = self.translate_expr(&while_loop.cond);
        self.builder
            .ins()
            .brif(cond_val, body_block, &[], end_block, &[]);

        self.builder.switch_to_block(body_block);
        self.builder.seal_block(body_block);
        if !self.translate_stmts(&while_loop.body) {
            self.builder.ins().jump(header_block, &[]);
        }
        self.builder.switch_to_block(end_block);

        self.builder.seal_block(header_block);
        self.builder.seal_block(end_block);
    }

    fn translate_ret(&mut self, expression: &tst::Expression) {
        let val = self.translate_expr(expression);
        self.builder.ins().return_(&[val]);
    }

    fn translate_local_call(
        &mut self,
        child_fn_key: tst::ChildFnKey,
        args: &[tst::Expression],
    ) -> Value {
        let program_fn_call = &self.function.callees[child_fn_key];
        assert!(program_fn_call.generics.is_empty());
        assert!(program_fn_call.dims.is_empty());
        let func_ref = self.function_ids[child_fn_key];

        let arg_vals = args
            .iter()
            .map(|arg| self.translate_expr(arg))
            .collect::<Vec<_>>();
        let inst = self.builder.ins().call(func_ref, &arg_vals);
        // TODO: handle unit return
        self.builder.inst_results(inst)[0]
    }
}
