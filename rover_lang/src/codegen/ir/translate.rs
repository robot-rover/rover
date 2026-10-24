use std::assert_matches;

use hashbrown::HashMap;
use index_vec::{IndexVec, index_vec};

use crate::builtins::{BinaryNumeric, CompareKind, INTEGER_ADD, INTEGER_LT, INTEGER_SUB};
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
            dims: Vec::new(),
        };

        let int = ResolvedType::scalar(Scalar::Integral);
        for dim_idx in 0..tst_function.named_dims.len() {

            let (arg_idx, arg_dim_idx) = tst_function.args.iter().enumerate().find_map(|(arg_idx, (_name, arg_ty))| {
                arg_ty.dims.iter().enumerate().find(|&(_idx, d)| {
                    matches!(d, &Dim::Variable(n) if n as usize == dim_idx)
                }).map(|(d_idx, _)| (arg_idx, d_idx))
            }).unwrap();

            let dim_pl = trans.place(&int);
            let arg_pl = trans.get_place_of_local(LocalVarKey::new(arg_idx));
            trans.push(Instr::Len { ptr: arg_pl, dim: arg_dim_idx, dest: dim_pl });
            trans.dims.push(dim_pl);
        }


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
    // TODO: Should this be an index vec?
    dims: Vec<PlaceKey>,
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

    fn translate_expr_new(&mut self, expr: &tst::Expression) -> PlaceKey {
        let dest = self.place(&expr.typ);
        self.translate_expr(expr, dest);
        dest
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
                self.translate_expr_new(expr);
            }
            tst::Statement::VarDef(var_def) => {
                let dest = self.get_place_of_local(var_def.slot);
                self.translate_expr(&var_def.value, dest);
            }
            tst::Statement::Assign(assign) => self.translate_assign(assign),
            tst::Statement::ForLoop(for_loop) => self.translate_for(for_loop),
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
                let mut dim_idx = 0;
                let mut ty = indexed.array.typ.clone();
                println!("INDEX ME {:?}", ty);
                let mut ptr = self.translate_expr_new(&indexed.array);
                for index in &indexed.indicies {
                    println!("Indexing into {:?}", self.types.get(self.places[ptr]));
                    match index {
                        tst::Index::Single(expr) => {
                            ty.dims.remove(dim_idx);
                            let new_ptr = self.place(&ty);
                            let idx_val = self.translate_expr_new(expr);
                            let index = Index::Select(idx_val);
                            self.push(Instr::Index { ptr, dim: dim_idx, index, dest: new_ptr});
                        },
                        // TODO: skip if both are none?
                        tst::Index::Sliced(start, end) => {
                            let start_val = start.as_ref().map(|expr| {
                                self.translate_expr_new(expr)
                            });
                            let end_val = end.as_ref().map(|expr| {
                                self.translate_expr_new(expr)
                            });
                            let index = Index::Slice(start_val, end_val);
                            self.push(Instr::Index { ptr, dim: dim_idx, index, dest: ptr});
                            dim_idx += 1;
                        },
                        tst::Index::Broadcast => {
                            ty.dims.insert(dim_idx, Dim::Broadcast);
                            let new_ptr = self.place(&ty);
                            let index = if ty.dims.len() == 1 {
                                // Special case for starting from a scalar
                                let int = ResolvedType::scalar(Scalar::Integral);
                                let length = self.place(&int);
                                self.push(Instr::Immediate(Immediate::Int(1), length));
                                self.push(Instr::Alloc { lengths: vec![length], dest: new_ptr });
                                ptr = new_ptr;
                                Index::Broadcast { insert: false }
                            } else {
                                Index::Broadcast { insert: true }
                            };
                            self.push(Instr::Index { ptr, dim: dim_idx, index, dest: new_ptr});
                            ptr = new_ptr;
                            dim_idx += 1;
                        },
                    };
                    self.push(Instr::Move { src: ptr, dest });
                }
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
                let int = ResolvedType::scalar(Scalar::Integral);
                let idx_pl = self.place(&int);
                let ptr_pl = self.place(&int);
                for (idx, element) in elements.iter().enumerate() {
                    self.push(Instr::Immediate(Immediate::Int(idx.try_into().unwrap()), idx_pl));
                    let index = Index::Select(idx_pl);
                    println!("Indexing via Lit into {:?}", self.types.get(self.places[dest]));
                    self.push(Instr::Index { ptr: dest, dim: 0, index, dest: ptr_pl });
                    let element_pl = self.translate_expr_new(element);
                    self.push(Instr::Move { src: element_pl, dest: ptr_pl });
                }

                return;
            },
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
            VariableRef::Dim(dim) => match dim {
                Dim::Constant(c) => self.push(Instr::Immediate(Immediate::Int(c.into()), dest)),
                Dim::Variable(i) => self.push(Instr::Move { src: self.dims[i as usize], dest }),
                _ => unreachable!(),
            },
        }
    }

    fn translate_call(&mut self, call: &tst::Call, dest: PlaceKey) {
        let args = call
            .args
            .iter()
            .map(|arg| {
                self.translate_expr_new(arg)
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

        let cond = self.translate_expr_new(&if_stmt.cond);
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
        let cond = self.translate_expr_new(&while_loop.cond);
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

    fn translate_range(&mut self, start: &tst::Expression, stop: &tst::Expression, dest: PlaceKey) {
        let start_pl = self.translate_expr_new(start);
        let stop_pl = self.translate_expr_new(stop);

        let int = ResolvedType::scalar(Scalar::Integral);
        let length = self.place(&int);
        self.push(Instr::Call { func: CallTarget::Builtin(INTEGER_SUB), args: vec![stop_pl, start_pl], dest: length });

        self.push(Instr::Alloc { lengths: vec![length],  dest});
    }

    fn translate_for(&mut self, for_loop: &tst::ForLoop) {
        let tst::ExpressionBody::Range(start, stop) = &for_loop.range.body else { panic!() };
        let loop_var = self.translate_expr_new(start);
        let end_var = self.translate_expr_new(stop);

        let pre_block = self.current_block;
        let body_block = self.new_block();
        self.current_block = body_block;
        let body_terminal = self.translate_stmts(&for_loop.body);
        self.current_block = pre_block;
        self.translate_arange(loop_var, end_var, body_block, body_terminal);
    }

    fn translate_arange(&mut self, loop_var: PlaceKey, end_var: PlaceKey, body_block: BlockKey, body_terminal: bool) {
        let header_block = self.new_block();
        let end_block = self.new_block();

        self.finish(TermInstr::Jump(header_block));
        self.current_block = header_block;
        let boolean = ResolvedType::scalar(Scalar::Boolean);
        let cond = self.place(&boolean);
        self.push(Instr::Call { func: CallTarget::Builtin(INTEGER_LT), args: vec![loop_var, end_var], dest: cond });
        self.finish(TermInstr::Branch {
            cond,
            true_block: body_block,
            false_block: end_block,
        });

        self.current_block = body_block;
        if !body_terminal {
            let int = ResolvedType::scalar(Scalar::Integral);
            let one = self.place(&int);
            self.push(Instr::Immediate(Immediate::Int(1), one));
            self.push(Instr::Call { func: CallTarget::Builtin(INTEGER_ADD), args: vec![loop_var, one], dest: loop_var});
            self.finish(TermInstr::Jump(header_block));
        }

        self.current_block = end_block;
    }
}

