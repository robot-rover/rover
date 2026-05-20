
use ena::unify::InPlaceUnificationTable;

use crate::{MultiMapExt, typing::types::Type};

use super::{
    check::{FuncScope, IndexKind}, TypeKey
};

#[derive(Clone, Debug)]
pub enum Constraint<'ast> {
    ArrayOf {
        elem_ty: TypeKey,
        array_ty: TypeKey,
    },
    IndexFrom {
        array_ty: TypeKey,
        ret_ty: TypeKey,
        index: Vec<IndexKind>,
    },
    Call {
        func: &'ast str,
        args_ty: Vec<TypeKey>,
        ret_ty: TypeKey,
    },
}

impl<'ast> Constraint<'ast> {
    pub fn get_type_keys(&self) -> Vec<&TypeKey> {
        match self {
            Constraint::ArrayOf {
                elem_ty, array_ty, ..
            } => vec![elem_ty, array_ty],
            Constraint::IndexFrom {
                array_ty, ret_ty, ..
            } => vec![array_ty, ret_ty],
            Constraint::Call {
                args_ty, ret_ty, ..
            } => args_ty.iter().chain(std::iter::once(ret_ty)).collect(),
            // Constraint::UnifyDims { .. } => vec![],
        }
    }

    pub fn get_type_keys_mut(&mut self) -> Vec<&mut TypeKey> {
        match self {
            Constraint::ArrayOf {
                elem_ty, array_ty, ..
            } => vec![elem_ty, array_ty],
            Constraint::IndexFrom {
                array_ty, ret_ty, ..
            } => vec![array_ty, ret_ty],
            Constraint::Call {
                args_ty, ret_ty, ..
            } => args_ty.iter_mut().chain(std::iter::once(ret_ty)).collect(),
            // Constraint::UnifyDims { .. } => vec![],
        }
    }
}

fn dims_delta(indicies: &Vec<IndexKind>) -> i32 {
    indicies
        .iter()
        .map(|ik| match ik {
            IndexKind::Reduce => -1,
            IndexKind::Keep => 0,
            IndexKind::New => 1,
        })
        .sum()
}

// fn check_dims(
//     ty_dims: &mut Vec<DimKey>,
//     expected_len: usize,
// ) {
//     assert!(
//         ty_dims.len() <= expected_len,
//         "Type has too many dims"
//     );
//     ty_dims.resize_with(expected_len, || {
//         let key = all_dims.len();
//         all_dims.push(Dim::Top);
//         key.into()
//     });
// }
//

// #[derive(Default)]
// struct DimLockResult {
//     elem_add_and_lock: Option<u8>,
//     array_add_and_lock: Option<u8>,
// }

fn try_lock_dims(types: &mut InPlaceUnificationTable<TypeKey>, elem: TypeKey, array: TypeKey, delta: i32) -> bool {
    let [elem_ty, array_ty] = types.probe_many_ref([elem, array]);

    match (&elem_ty.dims, &array_ty.dims) {
        (Some(_), Some(_)) => true,
        (Some(elem_dims), None) => {
            let expected_array_dims = (elem_dims.len() as i32 + delta).try_into().unwrap();
            let ty = types.context.array(expected_array_dims);
            types.unify_var_value(array, ty).unwrap();
            true
        },
        (None, Some(array_dims)) => {
            let expected_elem_dims = (array_dims.len() as i32 - delta).try_into().unwrap();
            let ty = types.context.array(expected_elem_dims);
            types.unify_var_value(elem, ty).unwrap();
            true
        },
        (None, None) => false,
    }
}

pub fn solve_constraints(fs: &mut FuncScope) {
    let fds = &mut fs.fds;

    // TODO: exit when no progress is made
    while let Some(constraint) = fds.constraints.pop_front() {
        match &constraint {
            &Constraint::ArrayOf {
                elem_ty,
                array_ty,
            } => {
                // Get references to the types (type key pointees)
                let is_locked = try_lock_dims(&mut fds.types, elem_ty, array_ty, 1);

                if is_locked {
                    let [elem, array] = fds.types.probe_many_ref([elem_ty, array_ty]);

                    let elem_sk = elem.scalar;
                    let array_sk = array.scalar;

                    // Now that they are fixed, unify with the element's dims
                    let elem_dims = elem.dims.clone().unwrap();
                    let arr_dims = array.dims.clone().unwrap();
                    for i in 0..elem_dims.len() {
                        let elem_dim_key = elem_dims[i];
                        let array_dim_key = arr_dims[i + 1];

                        fds.types.context.dim.unify_var_var(
                            elem_dim_key,
                            array_dim_key,
                        ).unwrap();

                    // Assumption: the scalars are already unified when the constraint was added
                    assert_eq!(
                        fds.types.context.scalar.find(elem_sk),
                        fds.types.context.scalar.find(array_sk)
                    );

                    }
                } else {
                    fds.constraints.push_back(constraint);
                }
            },
            &Constraint::IndexFrom {
                array_ty,
                ret_ty,
                ref index,
            } => {
                let delta = dims_delta(&index);
                let is_locked = try_lock_dims(&mut fds.types, ret_ty, array_ty, delta);

                if is_locked {
                    let [ret, array] = fds.types.probe_many_ref([ret_ty, array_ty]);

                    let ret_sk = ret.scalar;
                    let array_sk = array.scalar;

                    // Now that they are fixed, unify the dims
                    let mut arr_it = array.dims.clone().unwrap().into_iter();
                    let mut ret_it = ret.dims.clone().unwrap().into_iter();

                    for index_type in index.iter() {
                        match index_type {
                            IndexKind::Reduce => { arr_it.next().unwrap(); },
                            IndexKind::New => { ret_it.next().unwrap(); },
                            IndexKind::Keep => {
                                let a = arr_it.next().unwrap();
                                let r = ret_it.next().unwrap();
                                fds.types.context.dim.unify_var_var(a, r).unwrap();
                            },
                        }
                    }

                    // Assumption: the scalars are already unified when the constraint was added
                    assert_eq!(
                        fds.types.context.scalar.find(ret_sk),
                        fds.types.context.scalar.find(array_sk)
                    );

                }
            }
            Constraint::Call {
                func,
                args_ty,
                ret_ty: _,
            } => {
                // TODO: Eventually support auto-vectorize here
                let func_ty = fs.ms.functions.get(func).unwrap();
                if func_ty.args.len() != args_ty.len() {
                    panic!("Wrong number of arguments for function call");
                }

                let sks = func_ty.scalars.iter().map(|&sc| {
                    fds.types.context.scalar.new_key(sc)
                }).collect::<Vec<_>>();
                let dks = func_ty.dims.iter().map(|&dm| {
                    fds.types.context.dim.new_key(dm)
                }).collect::<Vec<_>>();
                let tks = func_ty.types.iter().map(|ty| {
                    let new_ty = Type {
                        scalar: sks[usize::from(ty.scalar)],
                        dims: ty.dims.as_ref().map(|dims| dims.iter().map(|&dk| dks[usize::from(dk)]).collect()),
                    };
                    fds.types.new_key(new_ty)
                }).collect::<Vec<_>>();

                for (&ck, &(_name, fk)) in args_ty.iter().zip(&func_ty.args) {
                    fds.types.unify_var_var(ck, tks[usize::from(fk)]).unwrap();
                }
            }
        }
    }
}
