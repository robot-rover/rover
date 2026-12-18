use std::assert_matches;

use hashbrown::HashMap;
use index_vec::IndexVec;
use itertools::Itertools;

use crate::builtins::{BinaryNumeric, CompareKind};
use crate::codegen::ir::*;
use crate::codegen::type_lowering::{INTEGRAL, RtTyDim, ToRtType};
use crate::indices::{ChildFnKey, ContractKey, DimVarKey, LocalVarKey, ProgramFnKey};
use crate::tst::ProgramFnCall;
use crate::unique_index_vec::UniqueIndexVec;
use crate::{Dim, ResolvedType, Scalar};
use crate::{VariableRef, parser::ast::AssignType, tst};

pub const INTEGER_SUB: CallTarget = CallTarget::Builtin(Builtin::BinaryNumeric {
    kind: BinaryNumeric::Subtract,
    integral: true,
});
pub const INTEGER_ADD: CallTarget = CallTarget::Builtin(Builtin::BinaryNumeric {
    kind: BinaryNumeric::Add,
    integral: true,
});
pub const INTEGER_MULT: CallTarget = CallTarget::Builtin(Builtin::BinaryNumeric {
    kind: BinaryNumeric::Multiply,
    integral: true,
});
pub const INTEGER_LT: CallTarget = CallTarget::Builtin(Builtin::BinaryNumeric {
    kind: BinaryNumeric::Compare {
        kind: CompareKind::Less,
        invert: false,
    },
    integral: true,
});
pub const INTEGER_EQ: CallTarget = CallTarget::Builtin(Builtin::BinaryNumeric {
    kind: BinaryNumeric::Compare {
        kind: CompareKind::Equal,
        invert: false,
    },
    integral: true,
});

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum RtIndex {
    Broadcast(PlaceKey),
    Slice(PlaceKey, PlaceKey),
    Select(PlaceKey),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MonoCall {
    pub pfc: ProgramFnCall,
    pub contracts: IndexVec<ContractKey, CallSite>,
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
        // TODO: next step: add init/val variables for each dim
        // Every time we encounter a value with a dim, either init or assert the dim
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
            // dims: IndexVec::new(),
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
                let pfc = pfc.clone().0;
                let function = &self.program.functions[mono_call.pfc.key];
                let contracts = function.children_contract_map.0[cfk]
                    .iter()
                    .map(|&c| {
                        match c {
                            tst::Child::Builtin(builtin, vec_dims) => {
                                let target = CallTarget::Builtin(builtin);
                                CallSite { target, vec_dims }
                            }
                            tst::Child::Contract(contract_key) => mono_call.contracts[contract_key],
                            tst::Child::Program(child_fn_key, vec_dims) => {
                                let pfc = function.callees[child_fn_key].0.clone();
                                let contracts = IndexVec::new();

                                // TODO: assuming fulfilling functions have no contracts of their own
                                // should actually just verify that all contracts have immediate
                                // resolvers, difficult given mutually recursive resolution?
                                assert!(self.program.functions[pfc.key].contracts.is_empty());

                                let func_id = self.get_fn_id(&MonoCall { pfc, contracts });
                                let target = CallTarget::Program(func_id);
                                CallSite { target, vec_dims }
                            }
                        }
                    })
                    .collect();
                self.get_fn_id(&MonoCall { pfc, contracts })
            })
            .collect();

        let mut body = IndexVec::new();
        let current_block = body.push(Block::default());

        let mut trans = FunctionTranslator {
            tst_function,
            function_ids,
            mono_call: &mono_call,
            current_block,

            body,
            types: UniqueIndexVec::new(),
            constants: UniqueIndexVec::new(),
            places: IndexVec::new(),
            dims: Vec::new(),
        };

        trans
            .places
            .push(trans.types.insert(tst_function.ret_type.to_rt_type(&trans)));
        let local_places = tst_function
            .locals
            .iter()
            .map(|ty| trans.types.insert(ty.to_rt_type(&trans)))
            .collect_vec();
        trans.places.extend(local_places);
        trans.places.extend(
            tst_function
                .named_dims
                .indices()
                .map(|_| trans.types.insert(RtType::Primitive(INTEGRAL))),
        );

        let terminal = trans.translate_stmts(&tst_function.body);

        // TODO: better checking of return validity in tst
        if !terminal {
            assert_matches!(tst_function.ret_type.scalar, Scalar::Unit);

            trans.finish(TermInstr::Return);
        }

        assert!(self.functions[func_id].replace(trans.compile()).is_none());
    }
}

pub struct FunctionTranslator<'a> {
    current_block: BlockKey,
    tst_function: &'a tst::FuncDef,
    function_ids: IndexVec<ChildFnKey, FunctionKey>,
    pub mono_call: &'a MonoCall,

    places: IndexVec<PlaceKey, TypeKey>,
    body: IndexVec<BlockKey, Block>,
    // TODO: types and places should be in substruct to enable getting type of place
    // in a method
    // TODO: maybe dedupe at the ResolvedType level for speeeeed
    types: UniqueIndexVec<TypeKey, RtType>,
    constants: UniqueIndexVec<ConstantKey, Literal>,
    // TODO: Should this be an index vec?
    dims: Vec<PlaceKey>,
}

impl<'a> FunctionTranslator<'a> {
    pub fn ret_place(&self) -> PlaceKey {
        PlaceKey::new(0)
    }

    pub fn arg_place(&self, arg_idx: usize) -> PlaceKey {
        assert!(arg_idx < self.tst_function.args.len());
        PlaceKey::new(arg_idx + 1)
    }

    pub fn dim_place(&self, dim_idx: DimVarKey) -> PlaceKey {
        assert!(dim_idx < self.tst_function.named_dims.len());
        PlaceKey::new(dim_idx.index() + self.tst_function.args.len() + 1)
    }

    fn push(&mut self, instr: Instr) {
        self.body[self.current_block].instructions.push(instr)
    }

    fn place<T: ToRtType>(&mut self, ty: &T) -> PlaceKey {
        let rt_type = ty.to_rt_type(&self);
        let ty_key = self.types.insert(rt_type);
        self.places.push(ty_key)
    }

    fn imm<T: Into<Immediate>>(&mut self, place: PlaceKey, imm: T) {
        self.push(Instr::Immediate(imm.into(), place));
    }

    fn imm_new<T: ToRtType, I: Into<Immediate>>(&mut self, ty: &T, imm: I) -> PlaceKey {
        let place = self.place(ty);
        self.push(Instr::Immediate(imm.into(), place));
        place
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
            .map(|(name, ty)| (name.clone(), self.types.insert(ty.to_rt_type(&self))))
            .collect();
        let ret_type = self
            .types
            .insert(self.tst_function.ret_type.to_rt_type(&self));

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

    pub fn get_place_of_local(&self, local: LocalVarKey) -> PlaceKey {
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
            tst::Statement::ForLoop(for_loop) => return self.translate_for(for_loop),
            tst::Statement::WhileLoop(while_loop) => return self.translate_while(while_loop),
            tst::Statement::IfStmt(if_stmt) => return self.translate_if(if_stmt),
            tst::Statement::Ret { val, .. } => {
                self.translate_ret(val);
                return true;
            }
            tst::Statement::Empty => {}
        }

        false
    }

    fn translate_expr(&mut self, expr: &tst::Expression, dest: PlaceKey) {
        let ty = &expr.typ;
        let ty_key = self.types.insert(ty.to_rt_type(&self));
        if ty_key != self.places[dest] {
            let expr_ty = self.types.get(ty_key);
            let dest_ty = self.types.get(self.places[dest]);
            match (expr_ty, dest_ty) {
                (RtType::Array(expr_elem, expr_dims),
                 RtType::Array(dest_elem, dest_dims))
                if expr_elem == dest_elem && expr_dims.len() == dest_dims.len() => {},
                _ => panic!("Incompatible `RtType`s! dest: {:?}, expr: {:?}", dest_ty, expr_ty),
            }
        }

        match &expr.body {
            tst::ExpressionBody::Literal(literal) => self.translate_lit(literal, dest),
            tst::ExpressionBody::Indexed(indexed) => self.translate_indexed(indexed, dest),
            tst::ExpressionBody::Ident(variable_ref) => self.translate_ident(*variable_ref, dest),
            tst::ExpressionBody::Call(call) => self.translate_call(call, dest),
            tst::ExpressionBody::Range(start, stop) => self.translate_range(start, stop, dest),
        }
    }

    fn dim_to_len(&mut self, rt_ty_dim: RtTyDim, if_dyn: Option<(PlaceKey, usize)>) -> PlaceKey {
        match rt_ty_dim {
            RtTyDim::Place(place_key) => place_key,
            RtTyDim::Const(c) => self.imm_new(&Scalar::Integral, c as i64),
            // TODO: better error message here
            RtTyDim::Dynamic => {
                let (arr, dim) = if_dyn.unwrap();
                let len = self.place(&Scalar::Integral);
                self.push(Instr::DynLen {
                    arr,
                    dim,
                    dest: len,
                });
                len
            }
        }
    }

    fn translate_indexed(&mut self, indexed: &tst::Indexed, dest: PlaceKey) {
        let ty = &dbg!(&indexed).array.typ;
        let _elem_ty = ty.scalar.to_rt_type(&self);
        let mut arr = self.translate_expr_new(&indexed.array);

        // TODO: handle indexing to a scalar
        let (dest_dims, dest_indirect) = match self.types.get(self.places[dest]) {
            RtType::Unit => todo!(),
            RtType::Primitive(_) => (Vec::new(), false),
            RtType::Array(_rt_type, rt_ty_dims) => (rt_ty_dims.clone(), true),
        };

        let (elem_ty, arr_dims) = match self.types.get(self.places[arr]) {
            RtType::Array(rt_type, rt_ty_dims) => (rt_type.as_ref(), rt_ty_dims),
            other => (other, &Vec::new()),
        };
        let elem_ty = elem_ty.clone();
        let arr_dims = arr_dims.clone();

        let mut arr_dim = 0;
        let mut output_dims = Vec::new();
        let mut indices = indexed
            .indicies
            .iter()
            .map(|index| {
                match index {
                    tst::Index::Broadcast => {
                        let dim = dest_dims[output_dims.len()];
                        let len = self.dim_to_len(dim, None);
                        output_dims.push(len);
                        RtIndex::Broadcast(len)
                    }
                    tst::Index::Single(index) => {
                        arr_dim += 1;
                        let place = self.translate_expr_new(index);
                        RtIndex::Select(place)
                    }
                    // TODO: maybe handle None,None special (since the dim is guaranteed to match)
                    tst::Index::Sliced(start_expr, end_expr) => {
                        let start = self.place(&Scalar::Integral);
                        if let Some(expr) = start_expr {
                            self.translate_expr(expr, start);
                        } else {
                            self.imm(start, 0i64);
                        }

                        let length = self.dim_to_len(arr_dims[arr_dim], Some((arr, arr_dim)));
                        let end = self.place(&Scalar::Integral);
                        if let Some(expr) = end_expr {
                            self.translate_expr(expr, end);
                        } else {
                            self.push(Instr::Move {
                                src: length,
                                dest: end,
                            });
                        }
                        let sliced_length = self.place(&Scalar::Integral);
                        self.push(Instr::Call {
                            func: INTEGER_SUB,
                            args: vec![end, start],
                            dest: sliced_length,
                        });

                        output_dims.push(sliced_length);

                        arr_dim += 1;
                        RtIndex::Slice(start, end)
                    }
                }
            })
            .collect_vec();

        for (idx, &pass_dim) in arr_dims.iter().enumerate().skip(arr_dim) {
            let length = self.dim_to_len(pass_dim, Some((arr, idx)));
            output_dims.push(length);
            indices.push(RtIndex::Slice(
                self.imm_new(&Scalar::Integral, 0i64),
                length,
            ));
        }

        // Length checks
        for (dest_dim, &out_dim) in dest_dims.iter().cloned().zip_eq(&output_dims) {
            // TODO: this is missing some automatic constant check passes since it is always a place
            self.translate_length_check(dest_dim, RtTyDim::Place(out_dim));
        }

        let prod = output_dims
            .iter()
            .cloned()
            .reduce(|lhs, rhs| {
                let dest = self.place(&Scalar::Integral);
                self.push(Instr::Call {
                    func: INTEGER_MULT,
                    args: vec![lhs, rhs],
                    dest,
                });
                dest
            })
            .unwrap_or_else(|| self.imm_new(&Scalar::Integral, Immediate::Int(1)));
        self.push(Instr::Alloc {
            lengths: output_dims,
            dest,
        });
        let flat = self.place(&RtType::Array(
            elem_ty.clone().into(),
            vec![RtTyDim::Place(prod)],
        ));
        self.push(Instr::Move {
            src: dest,
            dest: flat,
        });

        // Special case for starting from a scalar
        // Assuming we are setting up for a broadcast
        if ty.get_dims().len() == 0 {
            let elem = arr;
            arr = self.place(&RtType::Array(elem_ty.clone().into(), vec![]));
            self.push(Instr::Alloc {
                lengths: vec![],
                dest: arr,
            });
            self.push(Instr::Store { src: elem, arr });
        };

        let flat_idx = self.imm_new(&Scalar::Integral, 0i64);
        self.translate_indexed_inner(arr, &indices, &arr_dims, flat, flat_idx, elem_ty);
    }

    fn translate_indexed_inner(
        &mut self,
        arr: PlaceKey,
        indices: &[RtIndex],
        arr_dims: &[RtTyDim],
        flat: PlaceKey,
        flat_idx: PlaceKey,
        elem_ty: RtType,
    ) {
        if let [next_idx, rest @ ..] = indices {
            match *next_idx {
                RtIndex::Broadcast(end_var) => {
                    let loop_var = self.imm_new(&Scalar::Integral, 0i64);
                    self.translate_arange(loop_var, end_var, |ft| {
                        ft.translate_indexed_inner(arr, rest, arr_dims, flat, flat_idx, elem_ty);
                        false
                    });
                }
                RtIndex::Slice(start, end) => {
                    let inner_arr_ty =
                        RtType::Array(elem_ty.clone().into(), arr_dims[1..].to_vec());
                    let inner_arr = self.place(&inner_arr_ty);
                    self.translate_arange(start, end, |ft| {
                        ft.push(Instr::Index {
                            arr,
                            index: start,
                            dest: inner_arr,
                        });
                        ft.translate_indexed_inner(
                            arr,
                            rest,
                            &arr_dims[1..],
                            flat,
                            flat_idx,
                            elem_ty,
                        );
                        false
                    });
                }
                RtIndex::Select(select) => {
                    let inner_arr_ty =
                        RtType::Array(elem_ty.clone().into(), arr_dims[1..].to_vec());
                    let inner_arr = self.place(&inner_arr_ty);
                    self.push(Instr::Index {
                        arr,
                        index: select,
                        dest: inner_arr,
                    });
                    self.translate_indexed_inner(
                        inner_arr,
                        rest,
                        &arr_dims[1..],
                        flat,
                        flat_idx,
                        elem_ty,
                    );
                }
            }
        } else {
            let temp = self.place(&elem_ty);
            self.push(Instr::Load { arr, dest: temp });
            let flat_ptr = self.place(&RtType::Array(elem_ty.clone().into(), vec![]));
            self.push(Instr::Index {
                arr: flat,
                index: flat_idx,
                dest: flat_ptr,
            });
            self.push(Instr::Store {
                src: temp,
                arr: flat_ptr,
            });
            let one = self.imm_new(&Scalar::Integral, 1i64);
            self.push(Instr::Call {
                func: INTEGER_ADD,
                args: vec![flat_idx, one],
                dest: flat_idx,
            });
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
            }
            tst::Literal::Array(elements) => {
                assert!(elements.iter().all(|expr| expr.typ.get_dims().is_empty()));
                let dest_ty = self.types.get(self.places[dest]);
                let RtType::Array(elem_rt_ty, dims) = dest_ty.clone() else {
                    panic!()
                };
                assert_eq!(
                    dims.get(0),
                    Some(&RtTyDim::Const(elements.len().try_into().unwrap()))
                );

                let top_len = self.imm_new(&Scalar::Integral, elements.len());
                let lengths = vec![top_len];
                self.push(Instr::Alloc { lengths, dest });

                let index_val = self.place(&Scalar::Integral);
                let ptr = self.place(&RtType::Array(elem_rt_ty, vec![]));
                for (idx, element_expr) in elements.iter().enumerate() {
                    self.imm(index_val, idx);
                    self.push(Instr::Index {
                        arr: dest,
                        index: index_val,
                        dest: ptr,
                    });
                    let elem = self.translate_expr_new(element_expr);
                    self.push(Instr::Store {
                        src: elem,
                        arr: ptr,
                    });
                }

                return;
            }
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
            VariableRef::Dim(Dim::Constant(c)) => {
                self.imm(dest, Immediate::Int(c as i64));
            },
            VariableRef::Dim(Dim::Variable(v)) => {
                let src = self.dim_place(v);
                self.push(Instr::Move { src, dest });
            },
            VariableRef::Dim(_) => panic!(),
        }
    }

    fn translate_call(&mut self, call: &tst::Call, dest: PlaceKey) {
        let args = call
            .args
            .iter()
            .map(|arg| self.translate_expr_new(arg))
            .collect::<Vec<_>>();

        let func = match call.func.expect("This is Some if typechecking succeeds") {
            tst::Child::Builtin(builtin, vec_dims) => {
                let target = CallTarget::Builtin(builtin);
                CallSite { target, vec_dims }
            }
            tst::Child::Contract(contract_key) => self.mono_call.contracts[contract_key],
            tst::Child::Program(child_fn_key, vec_dims) => {
                let target = CallTarget::Program(self.function_ids[child_fn_key]);
                CallSite { target, vec_dims }
            }
        };

        if func.vec_dims == 0 {
            self.push(Instr::Call {
                func: func.target,
                args,
                dest,
            });
        } else {
            self.translate_vector_call(func, args, dest);
        }
    }

    fn translate_vector_call(&mut self, func: CallSite, args: Vec<PlaceKey>, dest: PlaceKey) {
        let CallSite { target, vec_dims } = func;

        if vec_dims == 0 {
            let args = args
                .into_iter()
                .map(|arg| {
                    if let RtType::Array(elem, dims) = &self.types.get(self.places[arg])
                        && dims.is_empty()
                    {
                        let elem = (**elem).clone();
                        let new_arg = self.place(&elem);
                        self.push(Instr::Load {
                            arr: arg,
                            dest: new_arg,
                        });
                        new_arg
                    } else {
                        arg
                    }
                })
                .collect();
            if let RtType::Array(elem, dims) = self.types.get(self.places[dest])
                && dims.is_empty()
            {
                let elem = (**elem).clone();
                let new_dest = self.place(&elem);
                self.push(Instr::Call {
                    func: target,
                    args,
                    dest: new_dest,
                });
                self.push(Instr::Store {
                    src: new_dest,
                    arr: dest,
                });
            } else {
                self.push(Instr::Call {
                    func: target,
                    args,
                    dest,
                });
            };
        } else {
            // TODO: if no return type, get dims from args
            let inner_func = CallSite {
                target,
                vec_dims: vec_dims - 1,
            };
            let int = ResolvedType::scalar(Scalar::Integral);
            let loop_pl = self.imm_new(&int, 0i64);
            let stop_pl = self.place(&int);
            let RtType::Array(_elem, dims) = self.types.get(self.places[dest]) else {
                panic!()
            };
            // TODO hoist out of loop
            match dims[0] {
                RtTyDim::Place(src) => {
                    self.push(Instr::Move { src, dest: stop_pl });
                }
                RtTyDim::Const(n) => self.imm(stop_pl, n as i64),
                RtTyDim::Dynamic => self.push(Instr::DynLen {
                    arr: dest,
                    dim: 0,
                    dest: stop_pl,
                }),
            }

            self.translate_arange(loop_pl, stop_pl, |ft| {
                let inner_args = args
                    .iter()
                    .map(|&arg| {
                        let RtType::Array(elem, ndims) = ft.types.get(ft.places[arg]) else {
                            panic!()
                        };
                        let inner_type = RtType::Array(elem.clone(), ndims[1..].to_vec());
                        let inner_arg = ft.place(&inner_type);
                        ft.push(Instr::Index {
                            arr: arg,
                            index: loop_pl,
                            dest: inner_arg,
                        });
                        inner_arg
                    })
                    .collect();

                let RtType::Array(elem, ndims) = ft.types.get(ft.places[dest]) else {
                    panic!()
                };
                let inner_dest_type = RtType::Array(elem.clone(), ndims[1..].to_vec());
                let inner_dest = ft.place(&inner_dest_type);
                ft.push(Instr::Index {
                    arr: dest,
                    index: loop_pl,
                    dest: inner_dest,
                });
                ft.translate_vector_call(inner_func, inner_args, inner_dest);

                false
            });
        }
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

    fn translate_while(&mut self, while_loop: &tst::WhileLoop) -> bool {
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
        let terminal = self.translate_stmts(&while_loop.body);
        if !terminal {
            self.finish(TermInstr::Jump(header_block));
            self.current_block = end_block;
        }

        terminal
    }

    fn translate_ret(&mut self, expression: &tst::Expression) {
        self.translate_expr(expression, PlaceKey::from_raw(0));
        self.finish(TermInstr::Return);
    }

    fn translate_range(&mut self, start: &tst::Expression, stop: &tst::Expression, dest: PlaceKey) {
        let start_pl = self.translate_expr_new(start);
        let stop_pl = self.translate_expr_new(stop);

        let length = self.place(&Scalar::Integral);
        self.push(Instr::Call {
            func: INTEGER_SUB,
            args: vec![stop_pl, start_pl],
            dest: length,
        });
        self.push(Instr::Alloc {
            lengths: vec![length],
            dest,
        });

        let arr_ty = self.types.get(self.places[dest]).clone();
        let RtType::Array(elem_ty, dims) = arr_ty else {
            panic!()
        };
        if let &[dim] = &*dims {
            self.translate_length_check(dim, RtTyDim::Place(length));
        } else {
            panic!()
        }

        let ptr_ty = RtType::Array(elem_ty, vec![]);
        let ptr = self.place(&ptr_ty);

        let loop_pl = self.imm_new(&Scalar::Integral, 0i64);
        let one = self.imm_new(&Scalar::Integral, 1i64);
        self.translate_arange(loop_pl, length, |ft| {
            ft.push(Instr::Index {
                arr: dest,
                index: loop_pl,
                dest: ptr,
            });
            ft.push(Instr::Store {
                src: start_pl,
                arr: ptr,
            });
            ft.push(Instr::Call {
                func: INTEGER_ADD,
                args: vec![start_pl, one],
                dest: start_pl,
            });
            false
        });
    }

    fn translate_for(&mut self, for_loop: &tst::ForLoop) -> bool {
        let tst::ExpressionBody::Range(start, stop) = &for_loop.range.body else {
            panic!()
        };
        let loop_var = self.translate_expr_new(start);
        let end_var = self.translate_expr_new(stop);

        self.translate_arange(loop_var, end_var, |ft| ft.translate_stmts(&for_loop.body))
    }

    fn translate_arange<F>(&mut self, loop_var: PlaceKey, end_var: PlaceKey, body: F) -> bool
    where
        F: FnOnce(&mut FunctionTranslator) -> bool,
    {
        let header_block = self.new_block();
        let body_block = self.new_block();
        let end_block = self.new_block();

        self.finish(TermInstr::Jump(header_block));
        self.current_block = header_block;
        let boolean = ResolvedType::scalar(Scalar::Boolean);
        let cond = self.place(&boolean);
        self.push(Instr::Call {
            func: INTEGER_LT,
            args: vec![loop_var, end_var],
            dest: cond,
        });
        self.finish(TermInstr::Branch {
            cond,
            true_block: body_block,
            false_block: end_block,
        });

        self.current_block = body_block;
        let terminal = body(self);
        if !terminal {
            let int = ResolvedType::scalar(Scalar::Integral);
            let one = self.place(&int);
            self.push(Instr::Immediate(Immediate::Int(1), one));
            self.push(Instr::Call {
                func: INTEGER_ADD,
                args: vec![loop_var, one],
                dest: loop_var,
            });
            self.finish(TermInstr::Jump(header_block));
            self.current_block = end_block;
        }

        terminal
    }

    fn translate_length_check(&mut self, expected: RtTyDim, actual: RtTyDim) {
        if expected == actual {
            return;
        }

        let expect_place = match expected {
            RtTyDim::Place(place_key) => place_key,
            RtTyDim::Const(n) => {
                let expect = self.place(&Scalar::Integral);
                self.push(Instr::Immediate(Immediate::Int(n as i64), expect));
                expect
            }
            RtTyDim::Dynamic => return,
        };
        let actual_place = match actual {
            RtTyDim::Place(place_key) => place_key,
            RtTyDim::Const(n) => {
                let actual = self.place(&Scalar::Integral);
                self.push(Instr::Immediate(Immediate::Int(n as i64), actual));
                actual
            }
            RtTyDim::Dynamic => panic!(),
        };

        let dest = self.place(&Scalar::Integral);
        self.push(Instr::Call {
            func: INTEGER_EQ,
            args: vec![expect_place, actual_place],
            dest,
        });
        self.push(Instr::Assert(dest));
    }
}
