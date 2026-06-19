
use std::iter;

use ena::unify::InPlaceUnificationTable;

use crate::typing::{check::{TypeScope, TypeScopeParts}, types::{FuncType, Scalar}};

use super::{
    check::{FuncScope, IndexKind}, TypeKey
};

#[derive(Clone, Debug)]
pub struct CallConstraint<'ast> {
    pub func: &'ast str,
    pub args_ty: Vec<TypeKey>,
    pub ret_ty: TypeKey,
}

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
    Call(CallConstraint<'ast>),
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
    // TODO: exit when no progress is made
    while let Some(constraint) = fs.constraints.pop_front() {
        match &constraint {
            &Constraint::ArrayOf {
                elem_ty,
                array_ty,
            } => {
                // Get references to the types (type key pointees)
                let is_locked = try_lock_dims(&mut fs.vals, elem_ty, array_ty, 1);

                if is_locked {
                    let [elem, array] = fs.vals.probe_many_ref([elem_ty, array_ty]);

                    let elem_sk = elem.scalar;
                    let array_sk = array.scalar;

                    // Now that they are fixed, unify with the element's dims
                    let elem_dims = elem.dims.clone().unwrap();
                    let arr_dims = array.dims.clone().unwrap();
                    for i in 0..elem_dims.len() {
                        let elem_dim_key = elem_dims[i];
                        let array_dim_key = arr_dims[i + 1];

                        fs.vals.context.dim.unify_var_var(
                            elem_dim_key,
                            array_dim_key,
                        ).unwrap();

                    // Assumption: the scalars are already unified when the constraint was added
                    assert_eq!(
                        fs.vals.context.scalar.find(elem_sk),
                        fs.vals.context.scalar.find(array_sk)
                    );

                    }
                } else {
                    fs.constraints.push_back(constraint);
                }
            },
            &Constraint::IndexFrom {
                array_ty,
                ret_ty,
                ref index,
            } => {
                let delta = dims_delta(&index);
                let is_locked = try_lock_dims(&mut fs.vals, ret_ty, array_ty, delta);

                if is_locked {
                    let [ret, array] = fs.vals.probe_many_ref([ret_ty, array_ty]);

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
                                fs.vals.context.dim.unify_var_var(a, r).unwrap();
                            },
                        }
                    }

                    // Assumption: the scalars are already unified when the constraint was added
                    assert_eq!(
                        fs.vals.context.scalar.find(ret_sk),
                        fs.vals.context.scalar.find(array_sk)
                    );

                } else {
                    fs.constraints.push_back(constraint);
                }
            }
            Constraint::Call(call_constraint) => {
                let CallConstraint { func, args_ty, ret_ty } = call_constraint;
                let mut ty_scope = fs.type_scope();
                let args: Vec<_> = args_ty.iter().map(|&arg| {
                    ty_scope.resolve_key(arg)
                }).collect();
                let ret = ty_scope.resolve_key(*ret_ty);
                println!("Solving call constraint for {}({:?}) -> {:?}", func, args, ret);
                // TODO: Eventually support auto-vectorize here
                let func_tys = fs.ms.functions.get_vec(func).unwrap();
                let mut valid_funcs = Vec::new();

                for func_ty in func_tys {
                    println!("  trying {:?}", func_ty);
                    if func_ty.args.len() != args_ty.len() {
                        continue;
                    }

                    if unify_fn_call(&mut fs.reborrow(), func_ty, args_ty, *ret_ty).is_ok() {
                        valid_funcs.push(func_ty);
                    }
                }

                match valid_funcs.as_slice() {
                    &[] => {
                        let constraint_has_ty_var = args_ty.iter().chain(iter::once(ret_ty)).any(|ty_key| {
                            let ty = fs.vals.probe_value(*ty_key);
                            let sc = fs.vals.context.scalar.probe_value(ty.scalar);
                            matches!(sc, Scalar::TyVar(_))
                        });
                        if constraint_has_ty_var {
                            // TODO: don't clone here
                            fs.contracts.push(call_constraint.clone());
                        } else {
                            panic!("No matching function found for call to {}", func);
                        }
                    },
                    &[only] => unify_fn_call(fs, only, args_ty, *ret_ty).unwrap(),
                    _ => fs.constraints.push_back(constraint),
                }
            }
        }
    }
}

fn unify_fn_call(fs: &mut FuncScope, func_ty: &FuncType, args_ty: &[TypeKey], ret_ty: TypeKey) -> Result<(), ()> {
    if func_ty.args.len() != args_ty.len() {
        return Err(());
    }

    let instance = func_ty.instantiate(&mut fs.vals);

    for (arg_ty, instance_arg_ty) in args_ty.iter().zip(instance.args.iter()) {
        fs.vals.unify_var_var(*arg_ty, *instance_arg_ty)?;
    }

    fs.vals.unify_var_var(ret_ty, instance.ret)?;

    Ok(())
}
