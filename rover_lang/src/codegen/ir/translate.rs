use std::assert_matches;

use hashbrown::HashMap;
use index_vec::IndexVec;

use crate::codegen::ir::*;
use crate::unique_index_vec::UniqueIndexVec;
use crate::{ContractKey, ProgramFnKey, tst::ProgramFnCall};
use crate::{ResolvedType, Scalar};
use crate::{
    VariableRef,
    parser::ast::AssignType,
    tst::{self, ChildFnKey},
};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MonoCall {
    pub pfc: ProgramFnCall,
    pub contracts: IndexVec<ContractKey, CallTarget>,
}

pub struct IrBuilder<'a> {
    // TODO: this should be a unique index map
    functions: IndexVec<FunctionKey, Option<Function>>,
    function_ids: HashMap<MonoCall, FunctionKey>,
    compilation_queue: Vec<(MonoCall, FunctionKey)>,
    program: &'a tst::Program,
}

impl<'a> IrBuilder<'a> {
    pub fn new(program: &'a tst::Program) -> Self {
        Self {
            functions: IndexVec::new(),
            function_ids: HashMap::new(),
            compilation_queue: Vec::new(),
            program,
        }
    }

    pub fn finish(self) -> Program {
        let functions = self.functions.into_iter().map(Option::unwrap).collect();
        Program { functions }
    }

    pub fn translate(&mut self, main_id: ProgramFnKey) -> FunctionKey {
        let main_pfc = ProgramFnCall {
            key: main_id,
            generics: Vec::new(),
            dims: Vec::new(),
        };
        let main_mono = MonoCall {
            pfc: main_pfc,
            contracts: IndexVec::new(),
        };
        let main_func_id = self.get_fn_id(&main_mono);

        while let Some((mono, func_id)) = self.compilation_queue.pop() {
            println!("Translating {:?}", mono);
            self.translate_fn(mono, func_id);
        }

        main_func_id
    }

    fn get_fn_id(&mut self, mono: &MonoCall) -> FunctionKey {
        let entry = self.function_ids.entry_ref(mono);
        *entry.or_insert_with(|| {
            let _f = &self.program.functions[mono.pfc.key];
            let id = self.functions.push(None);
            self.compilation_queue.push((mono.clone(), id));
            id
        })
    }

    fn translate_fn(&mut self, mono_call: MonoCall, func_id: FunctionKey) {
        let tst_function = &self.program.functions[mono_call.pfc.key];
        assert!(self.functions[func_id].is_none());
        println!(
            "callees: {:#?}, ccm: {:#?}",
            tst_function.callees, tst_function.children_contract_map
        );
        let function_ids = tst_function
            .callees
            .iter_enumerated()
            .map(|(cfk, pfc)| {
                // TODO: don't clone here!
                let pfc = pfc.clone();
                let function = &self.program.functions[mono_call.pfc.key];
                let contracts = function.children_contract_map.0[cfk]
                    .iter()
                    .map(|&c| {
                        match c {
                            tst::Child::Builtin(builtin) => CallTarget::Builtin(builtin),
                            tst::Child::Contract(contract_key) => mono_call.contracts[contract_key],
                            tst::Child::Program(child_fn_key) => {
                                let pfc = function.callees[child_fn_key].clone();
                                let contracts = IndexVec::new();

                                // TODO: assuming fulfilling functions have no contracts of their own
                                // should actually just verify that all contracts have immediate
                                // resolvers, difficult given mutually recursive resolution?
                                assert!(self.program.functions[pfc.key].contracts.is_empty());

                                let func_id = self.get_fn_id(&MonoCall { pfc, contracts });
                                CallTarget::Program(func_id)
                            }
                        }
                    })
                    .collect();
                self.get_fn_id(&MonoCall { pfc, contracts })
            })
            .collect();

        let mut types = UniqueIndexVec::new();
        let locals = tst_function
            .locals
            .iter()
            .map(|ty| types.insert(mono_call.lower_type(ty)))
            .collect();



        let mut body = IndexVec::new();
        let current_block = body.push(Block::default());

        let mut trans = FunctionTranslator {
            func_id,
            tst_function,
            function_ids,
            mono_call: &mono_call,
            current_block,

            body,
            types,
            constants: UniqueIndexVec::new(),
            locals,
        };

        let terminal = trans.translate_stmts(&tst_function.body);

        // TODO: better checking of return validity in tst
        if !terminal {
            assert_matches!(tst_function.ret_type.scalar, Scalar::Unit);

            let ck = trans.constants.insert(Literal::Unit);
            let val = trans.push(InstrKind::Constant(ck), &ResolvedType::unit());
            trans.finish(TermInstr::Return(Some(val)));
        }

        assert!(self.functions[func_id].replace(trans.compile()).is_none());
    }
}

struct FunctionTranslator<'a> {
    func_id: FunctionKey,
    current_block: BlockKey,
    tst_function: &'a tst::FuncDef,
    function_ids: IndexVec<ChildFnKey, FunctionKey>,
    mono_call: &'a MonoCall,

    locals: IndexVec<LocalVarKey, TypeKey>,
    body: IndexVec<BlockKey, Block>,
    // TODO: maybe dedupe at the ResolvedType level for speeeeed
    types: UniqueIndexVec<TypeKey, RtType>,
    constants: UniqueIndexVec<ConstantKey, Literal>,
}

impl<'a> FunctionTranslator<'a> {
    fn push(&mut self, kind: InstrKind, ty: &ResolvedType) -> InstrKey {
        let output = self.types.insert(self.mono_call.lower_type(&ty));
        self.body[self.current_block]
            .instructions
            .push(Instr { kind, output })
    }

    fn finish(&mut self, final_inst: TermInstr) {
        assert_matches!(
            self.body[self.current_block].terminator.replace(final_inst),
            None
        );
    }

    fn compile(mut self) -> Function {
        let args = self
            .tst_function
            .args
            .iter()
            .map(|(name, ty)| {
                (
                    name.clone(),
                    self.types.insert(self.mono_call.lower_type(ty)),
                )
            })
            .collect();
        let ret_type = self
            .types
            .insert(self.mono_call.lower_type(&self.tst_function.ret_type));

        Function {
            name: self.tst_function.name.clone(),
            is_pure: self.tst_function.is_pure,
            args,
            ret_type,
            body: self.body,
            locals: self.locals,
            types: self.types.finish(),
            constants: self.constants.finish(),
        }
    }

    fn alloc_stack_slot(&mut self, ty: &ResolvedType) -> Memory {
        // TODO: we lower this type twice
        let ty_key = self.types.insert(self.mono_call.lower_type(&ty));
        let slot = self.locals.push(ty_key);
        let ptr = self.push(InstrKind::Load { slot }, ty);
        Memory::at(ptr)
    }

    fn write_into(&mut self, val: InstrKey, mem: Memory) -> InstrKey {
        self.push(InstrKind::PtrStore { val, mem }, &ResolvedType::unit());
        mem.ptr
    }

    fn translate_stmts(&mut self, stmts: &[tst::Statement]) -> bool {
        // TODO: handle dead statements?
        stmts.iter().any(|stmt| self.translate_stmt(stmt))
    }

    fn new_block(&mut self) -> BlockKey {
        self.body.push(Block::default())
    }

    fn translate_stmt(&mut self, stmt: &tst::Statement) -> bool {
        match stmt {
            tst::Statement::Void(expr) => {
                self.translate_expr(expr, None);
            }
            tst::Statement::VarDef(var_def) => self.translate_var_def(var_def),
            tst::Statement::Assign(assign) => self.translate_assign(assign),
            tst::Statement::ForLoop(_for_loop) => todo!(),
            tst::Statement::WhileLoop(while_loop) => self.translate_while(while_loop),
            tst::Statement::IfStmt(if_stmt) => return self.translate_if(if_stmt),
            tst::Statement::Ret(expression) => {
                self.translate_ret(expression);
                return true;
            }
            tst::Statement::Empty => {}
        }

        false
    }

    fn translate_expr(&mut self, expr: &tst::Expression, into: Option<Memory>) -> InstrKey {
        let ty = &expr.typ;
        match &expr.body {
            tst::ExpressionBody::Literal(literal) => match into {
                Some(mem) => self.translate_lit_into(literal, ty, mem),
                None => self.translate_lit(literal, ty),
            },
            tst::ExpressionBody::Indexed(indexed) => {
                let mut ty = indexed.array.typ.clone();
                let mut ptr = self.translate_expr(&indexed.array, None);
                for index in &indexed.indicies {
                }

                ptr
            },
            tst::ExpressionBody::Ident(variable_ref) => {
                let val = self.translate_ident(*variable_ref, ty);
                match into {
                    Some(mem) => self.write_into(val, mem),
                    None => val,
                }
            }
            tst::ExpressionBody::Call(call) => self.translate_call(call, ty, into),
            tst::ExpressionBody::Range(_expression, _expression1) => todo!(),
        }
    }

    fn translate_lit(&mut self, lit: &tst::Literal, ty: &ResolvedType) -> InstrKey {
        let ir_lit = match lit {
            &tst::Literal::Int(i) => Literal::Int(i),
            &tst::Literal::Float(f) => Literal::Float(f.into()),
            tst::Literal::String(s) => Literal::String(s.clone()),
            &tst::Literal::Boolean(b) => Literal::Boolean(b),
            tst::Literal::Unit => Literal::Unit,
            tst::Literal::String(_) | tst::Literal::Array(_) => {
                let mem = self.alloc_stack_slot(ty);
                return self.translate_lit_into(lit, ty, mem);
            }
        };
        let ck = self.constants.insert(ir_lit);
        self.push(InstrKind::Constant(ck), ty)
    }

    fn translate_lit_into(&mut self, lit: &tst::Literal, ty: &ResolvedType, mem: Memory) -> InstrKey {
        match lit {
            tst::Literal::Array(expressions) => {
                for (idx, expr) in expressions.iter().enumerate() {
                    let element_mem = mem.bump(idx);
                    self.translate_expr(expr, Some(element_mem));
                }
            },
            tst::Literal::String(_) => panic!(),
            _ => {
                let val = self.translate_lit(lit, ty);
                self.push(InstrKind::PtrStore { val, mem }, &ResolvedType::unit());
            }
        };

        mem.ptr
    }

    fn translate_ident(&mut self, variable_ref: VariableRef, ty: &ResolvedType) -> InstrKey {
        match variable_ref {
            VariableRef::Local(slot) => self.push(InstrKind::Load { slot }, ty),
            VariableRef::Global(_global_var_key) => todo!(),
            VariableRef::Dim(_dim) => todo!(),
        }
    }

    fn translate_call(&mut self, call: &tst::Call, ty: &ResolvedType, into: Option<Memory>) -> InstrKey {
        let args = call
            .args
            .iter()
            .map(|arg| self.translate_expr(arg, None))
            .collect::<Vec<_>>();

        match call.func {
            tst::Child::Builtin(builtin) => self.translate_builtin(builtin, args, ty, into),
            tst::Child::Contract(contract_key) => match self.mono_call.contracts[contract_key] {
                CallTarget::Builtin(builtin) => self.translate_builtin(builtin, args, ty, into),
                CallTarget::Program(func_key) => self.translate_call_inst(func_key, args, ty, into),
            },
            tst::Child::Program(child_fn_key) => {
                let func_ref = self.function_ids[child_fn_key];
                self.translate_call_inst(func_ref, args, ty, into)
            }
        }
    }

    fn translate_var_def(&mut self, var_def: &tst::VarDef) {
        self.translate_store(&var_def.value, var_def.slot);
    }

    fn translate_assign(&mut self, assign: &tst::Assign) {
        // TODO: this breaks if the variable is read from in the new assignment
        assert_matches!(assign.typ, AssignType::Assign);
        if let &tst::ExpressionBody::Ident(VariableRef::Local(slot)) = &assign.target.body {
            self.translate_store(&assign.value, slot);
        } else {
            unimplemented!("Only simple assignment is implemented");
        }
    }

    fn translate_store(&mut self, value: &tst::Expression, slot: LocalVarKey) {
        let rt_type = self.mono_call.lower_type(&value.typ);
        if rt_type.needs_slot() {
            let ptr = self.push(InstrKind::Load { slot }, &value.typ);
            self.translate_expr(value, Some(Memory::at(ptr)));
        } else {
            let val = self.translate_expr(value, None);

            self.push(
                InstrKind::Store {
                    slot,
                    val,
                },
                &ResolvedType::unit(),
            );
        }
    }

    fn translate_if(&mut self, if_stmt: &tst::IfStmt) -> bool {
        let then_block = self.new_block();
        let else_block = self.new_block();
        let merge_block = self.new_block();

        let cond = self.translate_expr(&if_stmt.cond, None);
        self.finish(TermInstr::Branch {
            cond,
            true_block: then_block,
            false_block: else_block,
        });

        self.current_block = then_block;
        let body_terminal = self.translate_stmts(&if_stmt.body);
        if !body_terminal {
            self.finish(TermInstr::Jump(merge_block));
        }

        self.current_block = else_block;
        let else_terminal = self.translate_stmts(&if_stmt.else_body);
        if !else_terminal {
            self.finish(TermInstr::Jump(merge_block));
        }

        if body_terminal && else_terminal {
            true
        } else {
            self.current_block = merge_block;
            false
        }
    }

    fn translate_while(&mut self, while_loop: &tst::WhileLoop) {
        let header_block = self.new_block();
        let body_block = self.new_block();
        let end_block = self.new_block();

        self.finish(TermInstr::Jump(header_block));
        self.current_block = header_block;
        let cond = self.translate_expr(&while_loop.cond, None);
        self.finish(TermInstr::Branch {
            cond,
            true_block: body_block,
            false_block: end_block,
        });

        self.current_block = body_block;
        if !self.translate_stmts(&while_loop.body) {
            self.finish(TermInstr::Loop(header_block));
        }

        self.current_block = end_block;
    }

    fn translate_ret(&mut self, expression: &tst::Expression) {
        let ret_ty = self.mono_call.lower_type(&expression.typ);
        if ret_ty.needs_slot() {
            let mem = Memory::at(self.push(InstrKind::GetReturnSlot, &expression.typ));
            self.translate_expr(expression, Some(mem));
            self.finish(TermInstr::Return(None));

        } else {
            let val = self.translate_expr(expression, None);
            self.finish(TermInstr::Return(Some(val)));
        };
    }

    fn translate_call_inst(
        &mut self,
        func_key: FunctionKey,
        args: Vec<InstrKey>,
        ret_ty: &ResolvedType,
        into: Option<Memory>,
    ) -> InstrKey {
        let func = CallTarget::Program(func_key);
        self.push(InstrKind::Call { func, args }, ret_ty)
    }

    fn translate_builtin(
        &mut self,
        builtin: Builtin,
        args: Vec<InstrKey>,
        ret_ty: &ResolvedType,
        into: Option<Memory>,
    ) -> InstrKey {
        let func = CallTarget::Builtin(builtin);
        self.push(InstrKind::Call { func, args }, ret_ty)
    }
}

enum Place {
    Pointer(InstrKey),
}
