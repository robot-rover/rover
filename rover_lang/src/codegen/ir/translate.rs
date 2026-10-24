use std::assert_matches;

use hashbrown::HashMap;
use index_vec::{IndexVec, index_vec};

use crate::builtins::BinaryNumeric;
use crate::codegen::ir::*;
use crate::unique_index_vec::UniqueIndexVec;
use crate::{ContractKey, ProgramFnKey, tst::ProgramFnCall};
use crate::{Dim, ResolvedType, Scalar};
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
        let mut places = index_vec![types.insert(mono_call.lower_type(&tst_function.ret_type))];
        places.extend(tst_function
            .locals
            .iter()
            .map(|ty| types.insert(mono_call.lower_type(ty))));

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
            places,
        };

        let terminal = trans.translate_stmts(&tst_function.body);

        // TODO: better checking of return validity in tst
        if !terminal {
            assert_matches!(tst_function.ret_type.scalar, Scalar::Unit);

            trans.finish(TermInstr::Return);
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

    places: IndexVec<PlaceKey, TypeKey>,
    body: IndexVec<BlockKey, Block>,
    // TODO: maybe dedupe at the ResolvedType level for speeeeed
    types: UniqueIndexVec<TypeKey, RtType>,
    constants: UniqueIndexVec<ConstantKey, Literal>,
}

impl<'a> FunctionTranslator<'a> {
    fn push(&mut self, instr: Instr) {
        self.body[self.current_block]
            .instructions
            .push(instr)
    }

    fn place(&mut self, ty: &ResolvedType) -> PlaceKey {
        let ty_key = self.types.insert(self.mono_call.lower_type(ty));
        self.places.push(ty_key)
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
            places: self.places,
            types: self.types.finish(),
            constants: self.constants.finish(),
        }
    }

    fn get_place_of_local(&self, local: LocalVarKey) -> PlaceKey {
        // Return is zero, so add one to convert
        PlaceKey::from_raw(local.raw() + 1)
    }

    // fn write_into(&mut self, val: InstrKey, mem: Memory) -> InstrKey {
    //     self.push(InstrKind::PtrStore { val, mem }, &ResolvedType::unit());
    //     mem.ptr
    // }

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
                let dest = self.place(&expr.typ);
                self.translate_expr(expr, dest);
            }
            tst::Statement::VarDef(var_def) => {
                let dest = self.get_place_of_local(var_def.slot);
                self.translate_expr(&var_def.value, dest);
            }
            tst::Statement::Assign(assign) => self.translate_assign(assign),
            tst::Statement::ForLoop(_for_loop) => todo!(),
            tst::Statement::WhileLoop(while_loop) => self.translate_while(while_loop),
            tst::Statement::IfStmt(if_stmt) => return self.translate_if(if_stmt),
            tst::Statement::Ret(expr) => {
                self.translate_ret(expr);
                return true;
            }
            tst::Statement::Empty => {}
        }

        false
    }

    fn translate_expr(&mut self, expr: &tst::Expression, dest: PlaceKey) {
        let ty = &expr.typ;
        let ty_key = self.types.insert(self.mono_call.lower_type(ty));
        assert_eq!(ty_key, self.places[dest]);

        match &expr.body {
            tst::ExpressionBody::Literal(literal) => self.translate_lit(literal, dest),
            tst::ExpressionBody::Indexed(indexed) => {
                // let mut dim_idx = 0;
                // let mut ty = indexed.array.typ.clone();
                // let mut ptr = self.translate_expr(&indexed.array, None);
                // for index in &indexed.indicies {
                //     let (delta, index) = match index {
                //         tst::Index::Single(expr) => {
                //             ty.dims.remove(dim_idx);
                //             let index_val = self.translate_expr(expr, None);
                //             (0, Index::Select(index_val))
                //         },
                //         // TODO: skip if both are none?
                //         tst::Index::Sliced(start, end) => {
                //             let start_val = start.as_ref().map(|expr| self.translate_expr(expr, None));
                //             let end_val = end.as_ref().map(|expr| self.translate_expr(expr, None));
                //             (1, Index::Slice(start_val, end_val))
                //         },
                //         tst::Index::Broadcast => {
                //             ty.dims.insert(dim_idx, Dim::Dynamic);
                //             (1, Index::Broadcast)
                //         },
                //     };
                //     ptr = self.push(Instr::Index { ptr, dim: dim_idx, index }, &ty);
                //     dim_idx += delta;
                // }

                // ptr
                todo!()
            },
            tst::ExpressionBody::Ident(variable_ref) => self.translate_ident(*variable_ref, dest),
            tst::ExpressionBody::Call(call) => self.translate_call(call, dest),
            tst::ExpressionBody::Range(start, stop) => self.translate_range(start, stop, dest),
        }
    }

    fn translate_lit(&mut self, lit: &tst::Literal, dest: PlaceKey) {
        let ir_imm = match lit {
            &tst::Literal::Int(i) => Immediate::Int(i),
            &tst::Literal::Float(f) => Immediate::Float(f.into()),
            &tst::Literal::Boolean(b) => Immediate::Boolean(b),
            tst::Literal::Unit => Immediate::Unit,
            tst::Literal::String(s) => {
                let ck = self.constants.insert(Literal::String(s.clone()));
                return self.push(Instr::Constant(ck, dest));
            },
            tst::Literal::Array(elements) => {
                assert!(elements.iter().all(|expr| expr.typ.dims.is_empty()));
                let len_ty= ResolvedType::scalar(Scalar::Integral);
                let top_len = self.place(&len_ty);
                self.push(Instr::Immediate(Immediate::Int(i64::try_from(elements.len()).unwrap()), top_len));
                let lengths = vec![top_len];
                self.push(Instr::Alloc { lengths, dest });
                let idx_ty = ResolvedType::scalar(Scalar::Integral);
                let idx_pl = self.place(&idx_ty);
                for (idx, element) in elements.iter().enumerate() {
                    let element_pl = self.place(&element.typ);
                    self.push(Instr::Immediate(Immediate::Int(idx.try_into().unwrap()), idx_pl));
                    let index = Index::Select(idx_pl);
                    self.push(Instr::Index { ptr: dest, dim: 0, index, dest: element_pl });
                    self.translate_expr(element, element_pl);
                }

                return;
            },
            _ => unimplemented!(),
        };
        self.push(Instr::Immediate(ir_imm, dest));
    }

    fn translate_ident(&mut self, variable_ref: VariableRef, dest: PlaceKey) {
        match variable_ref {
            VariableRef::Local(slot) => {
                let src = self.get_place_of_local(slot);
                self.push(Instr::Move { src, dest })
            }
            VariableRef::Global(_global_var_key) => todo!(),
            VariableRef::Dim(_dim) => todo!(),
        }
    }

    fn translate_call(&mut self, call: &tst::Call, dest: PlaceKey) {
        let args = call
            .args
            .iter()
            .map(|arg| {
                let place = self.place(&arg.typ);
                self.translate_expr(arg, place);
                place
            }).collect::<Vec<_>>();

        let func = match call.func {
            tst::Child::Builtin(builtin) => CallTarget::Builtin(builtin),
            tst::Child::Contract(contract_key) => match self.mono_call.contracts[contract_key] {
                CallTarget::Builtin(builtin) => CallTarget::Builtin(builtin),
                CallTarget::Program(func_key) => CallTarget::Program(func_key),
            },
            tst::Child::Program(child_fn_key) => CallTarget::Program(self.function_ids[child_fn_key]),
        };

        self.push(Instr::Call { func, args, dest });
    }

    fn translate_assign(&mut self, assign: &tst::Assign) {
        assert_matches!(assign.typ, AssignType::Assign);
        if let &tst::ExpressionBody::Ident(VariableRef::Local(slot)) = &assign.target.body {
            let dest = self.get_place_of_local(slot);
            self.translate_expr(&assign.value, dest);
        } else {
            unimplemented!("Only simple assignment is implemented");
        }
    }

    fn translate_if(&mut self, if_stmt: &tst::IfStmt) -> bool {
        let then_block = self.new_block();
        let else_block = self.new_block();
        let merge_block = self.new_block();

        let cond = self.place(&if_stmt.cond.typ);
        self.translate_expr(&if_stmt.cond, cond);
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
        let cond = self.place(&while_loop.cond.typ);
        self.translate_expr(&while_loop.cond, cond);
        self.finish(TermInstr::Branch {
            cond,
            true_block: body_block,
            false_block: end_block,
        });

        self.current_block = body_block;
        if !self.translate_stmts(&while_loop.body) {
            self.finish(TermInstr::Jump(header_block));
        }

        self.current_block = end_block;
    }

    fn translate_ret(&mut self, expression: &tst::Expression) {
        let ret_ty = self.mono_call.lower_type(&expression.typ);
        if ret_ty.needs_slot() {
            todo!("Call memcpy");
        } else {
            self.translate_expr(expression, PlaceKey::from_raw(0));
        };
        self.finish(TermInstr::Return);
    }

    fn translate_range(&self, start: &tst::Expression, stop: &tst::Expression, dest: PlaceKey) {
        // let start_val = self.translate_expr(start, None);
        // let stop_val = self.translate_expr(stop, None);
        // let int = ResolvedType::scalar(Scalar::Integral);
        // let length = self.translate_builtin(Builtin::BinaryNumeric { kind: BinaryNumeric::Subtract, integral: true }, vec![stop, start], &int, None);
        // let ptr = self.push(InstrKind::Alloc { lengths: vec![length] }, ty);
        todo!()
    }
}

