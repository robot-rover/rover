use std::{iter, mem};

use ena::unify::InPlaceUnificationTable;
use itertools::Itertools;

use crate::{
    CallKey, MultiMapExt,
    typing::{
        format::Types,
        functions::{CallKind, FuncInstance, FuncType},
        scope::{TypeScope, TypeScopeParts},
        types::{Dim, Scalar, Type},
    },
};

use super::{
    TypeKey,
    scope::{FuncScope, IndexKind},
};

#[derive(Clone, Debug)]
pub struct CallConstraint<'ast> {
    pub func: &'ast str,
    pub args_ty: Vec<TypeKey>,
    pub ret_ty: TypeKey,
    pub call_key: CallKey,
}

#[derive(Clone, Debug)]
pub enum Constraint<'ast> {
    ArrayOf {
        elem_ty: TypeKey,
        array_ty: TypeKey,
        len: usize,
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

fn try_lock_dims(
    types: &mut InPlaceUnificationTable<TypeKey>,
    elem: TypeKey,
    array: TypeKey,
    delta: i32,
) -> bool {
    let [elem_ty, array_ty] = types.probe_many_ref([elem, array]);

    match (&elem_ty.dims, &array_ty.dims) {
        (Some(_), Some(_)) => true,
        (Some(elem_dims), None) => {
            let expected_array_dims = (elem_dims.len() as i32 - delta).try_into().unwrap();
            let ty = types.context.array(expected_array_dims);
            types.unify_var_value(array, ty).unwrap();
            true
        }
        (None, Some(array_dims)) => {
            let expected_elem_dims = (array_dims.len() as i32 + delta).try_into().unwrap();
            let ty = types.context.array(expected_elem_dims);
            types.unify_var_value(elem, ty).unwrap();
            true
        }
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
                len,
            } => {
                let mut ts = fs.as_scope();
                println!(
                    "Solving ArrayOf constraint: {:?} = [{:?}]",
                    ts.render_key(array_ty),
                    ts.render_key(elem_ty)
                );
                // Get references to the types (type key pointees)
                let is_locked = try_lock_dims(&mut fs.vals, elem_ty, array_ty, -1);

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

                        fs.vals
                            .context
                            .dim
                            .unify_var_var(elem_dim_key, array_dim_key)
                            .unwrap();
                    }

                    // Assumption: the scalars are already unified when the constraint was added
                    assert_eq!(
                        fs.vals.context.scalar.find(elem_sk),
                        fs.vals.context.scalar.find(array_sk)
                    );

                    // Match the array's top dim to the length of the literal
                    fs.vals
                        .context
                        .dim
                        .unify_var_value(arr_dims[0], Dim::Constant(len))
                        .unwrap();

                    let mut ts = fs.as_scope();
                    println!(
                        "  solved: {:?} = [{:?}]",
                        ts.render_key(array_ty),
                        ts.render_key(elem_ty)
                    );
                } else {
                    fs.constraints.push_back(constraint);
                }
            }
            &Constraint::IndexFrom {
                array_ty,
                ret_ty,
                ref index,
            } => {
                let mut ts = fs.as_scope();
                println!(
                    "Solving IndexFrom constraint: {:?} = {:?}{:?}",
                    ts.render_key(ret_ty),
                    ts.render_key(array_ty),
                    index
                );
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
                            IndexKind::Reduce => {
                                arr_it.next().unwrap();
                            }
                            IndexKind::New => {
                                ret_it.next().unwrap();
                            }
                            IndexKind::Keep => {
                                let a = arr_it.next().unwrap();
                                let r = ret_it.next().unwrap();
                                fs.vals.context.dim.unify_var_var(a, r).unwrap();
                            }
                        }
                    }

                    // Assumption: the scalars are already unified when the constraint was added
                    assert_eq!(
                        fs.vals.context.scalar.find(ret_sk),
                        fs.vals.context.scalar.find(array_sk)
                    );

                    let mut ts = fs.as_scope();
                    println!(
                        "  solved: {:?} = {:?}{:?}",
                        ts.render_key(ret_ty),
                        ts.render_key(array_ty),
                        index
                    );
                } else {
                    fs.constraints.push_back(constraint);
                }
            }
            Constraint::Call(call_constraint) => {
                let CallConstraint {
                    func,
                    args_ty,
                    ret_ty,
                    call_key,
                } = call_constraint;
                let ms = fs.ms;
                let mut ty_scope = fs.as_scope();
                let inst = ty_scope.render_func(&FuncInstance {
                    args: args_ty.clone(),
                    generics: Vec::new(),
                    dims: Vec::new(),
                    ret: *ret_ty,
                });
                println!("Solving call constraint for {}{:?}", func, inst);
                let mut valid_funcs = Vec::new();
                let mut valid_vectored_funcs = Vec::new();

                for &func_key in ms.function_vis.get_iter(func) {
                    let (_func_kind, func_ty) = &ms.functions[func_key];
                    let mut ty_scope = fs.as_scope();
                    println!("  trying {func}{:?}", Types(func_ty));
                    if func_ty.args.len() != args_ty.len() {
                        continue;
                    }

                    let arg_zip = args_ty
                        .iter()
                        .zip(func_ty.args.iter().map(|(_name, arg_ty)| arg_ty));
                    let ret_zip = iter::once((ret_ty, &func_ty.ret));
                    let mut dim_deltas = Vec::new();
                    for (arg_tk, param_ty) in arg_zip.chain(ret_zip) {
                        println!(
                            "arg: {:?}, param: {:?}",
                            ty_scope.render_key(*arg_tk),
                            param_ty
                        );
                        let arg_ty = ty_scope.vals.probe_value(*arg_tk);
                        if let Some(arg_dims) = &arg_ty.dims {
                            dim_deltas.push(arg_dims.len() as i64 - param_ty.dims.len() as i64);
                        }
                    }
                    dim_deltas.sort();

                    match dim_deltas
                        .into_iter()
                        .dedup()
                        .collect::<Vec<_>>()
                        .as_slice()
                    {
                        [] | [0] => fs.as_scope().scoped_borrow(|ts| {
                            if unify_fn_call(ts, func_ty, args_ty, *ret_ty).is_ok() {
                                valid_funcs.push(func_key);
                            }
                        }),
                        &[delta] if delta > 0 => fs.as_scope().scoped_borrow(|ts| {
                            if unify_vectored_fn_call(ts, func_ty, args_ty, *ret_ty, delta as usize)
                                .is_ok()
                            {
                                valid_vectored_funcs.push((func_key, delta as usize));
                            }
                        }),
                        _ => {}
                    }
                }

                match valid_funcs.as_slice() {
                    &[] => {}
                    &[key] => {
                        let (_func_kind, only) = &ms.functions[key];
                        println!("  unifying with function: {func}{:?}", Types(only));
                        let instance =
                            unify_fn_call(fs.as_scope(), only, args_ty, *ret_ty).unwrap();
                        let call_kind = CallKind::ModuleFn {
                            key,
                            generics: instance.generics,
                            dims: instance.dims,
                        };
                        assert!(mem::replace(&mut fs.calls[*call_key], Some(call_kind)).is_none());
                        println!("  solved");
                        continue;
                    }
                    _ => {
                        fs.constraints.push_back(constraint);
                        continue;
                    }
                }

                match valid_vectored_funcs.as_slice() {
                    &[] => {}
                    &[(key, delta)] => {
                        let (_func_kind, only) = &ms.functions[key];
                        println!(
                            "  solved with vectored function: {func}{:?}{{{delta}}}",
                            Types(only)
                        );
                        let instance =
                            unify_vectored_fn_call(fs.as_scope(), only, args_ty, *ret_ty, delta)
                                .unwrap();
                        let call_kind = CallKind::ModuleFn {
                            key,
                            generics: instance.generics,
                            dims: instance.dims,
                        };
                        assert!(mem::replace(&mut fs.calls[*call_key], Some(call_kind)).is_none());
                        println!("  solved");
                        continue;
                    }
                    _ => {
                        fs.constraints.push_back(constraint);
                        continue;
                    }
                }

                let constraint_has_ty_var =
                    args_ty.iter().chain(iter::once(ret_ty)).any(|ty_key| {
                        let ty = fs.vals.probe_value(*ty_key);
                        let sc = fs.vals.context.scalar.probe_value(ty.scalar);
                        matches!(sc, Scalar::TyVar(_))
                    });
                if constraint_has_ty_var {
                    // TODO: don't clone here
                    let contract_key = fs.contracts.push(call_constraint.clone());
                    assert!(
                        mem::replace(
                            &mut fs.calls[*call_key],
                            Some(CallKind::Contract(contract_key))
                        )
                        .is_none()
                    );
                } else {
                    panic!("No matching function found for call to {}", func);
                }
            }
        }
    }
}

fn unify_vectored_fn_call<'ast>(
    mut ts: TypeScopeParts,
    func_ty: &FuncType<&'ast str>,
    args_ty: &[TypeKey],
    ret_ty: TypeKey,
    vectored_dims: usize,
) -> Result<FuncInstance, ()> {
    if func_ty.args.len() != args_ty.len() {
        return Err(());
    }

    let instance = func_ty.instantiate(&mut ts.vals);

    for (arg_tk, param_tk) in args_ty
        .iter()
        .zip(instance.args.iter())
        .chain(iter::once((&ret_ty, &instance.ret)))
    {
        let [param_ty, arg_ty] = ts.vals.probe_many_ref([*param_tk, *arg_tk]);
        let param_ty = param_ty.clone();
        let arg_ty = arg_ty.clone();
        ts.vals
            .context
            .scalar
            .unify_var_var(param_ty.scalar, arg_ty.scalar)?;

        match (param_ty.dims, arg_ty.dims) {
            (Some(param_dims), Some(arg_dims)) => {
                for (param_dim, arg_dim) in
                    param_dims.iter().zip(arg_dims.iter().skip(vectored_dims))
                {
                    ts.vals.context.dim.unify_var_var(*param_dim, *arg_dim)?;
                }
            }
            (None, Some(arg_dims)) => {
                let new_param_ty = Type {
                    scalar: param_ty.scalar,
                    dims: Some(arg_dims[vectored_dims..].to_vec()),
                };
                ts.vals.unify_var_value(*param_tk, new_param_ty)?;
            }
            (Some(param_dims), None) => {
                let new_arg_dims = iter::repeat_with(|| ts.vals.context.dim.new_key(Dim::Top))
                    .take(vectored_dims)
                    .chain(param_dims)
                    .collect();
                let new_arg_ty = Type {
                    scalar: arg_ty.scalar,
                    dims: Some(new_arg_dims),
                };
                ts.vals.unify_var_value(*arg_tk, new_arg_ty)?;
            }
            (None, None) => {}
        };
    }

    // Unify vectored dimensions together
    for vectored_dim_idx in 0..vectored_dims {
        let vectored_dim_key = ts.vals.context.dim.new_key(Dim::Top);
        for arg_tk in args_ty.iter().chain(iter::once(&ret_ty)) {
            let ty = ts.vals.probe_value(*arg_tk);
            ts.vals
                .context
                .dim
                .unify_var_var(ty.dims.unwrap()[vectored_dim_idx], vectored_dim_key)?;
        }
    }

    Ok(instance)
}

fn unify_fn_call<'ast>(
    mut ts: TypeScopeParts,
    func_ty: &FuncType<&'ast str>,
    args_ty: &[TypeKey],
    ret_ty: TypeKey,
) -> Result<FuncInstance, ()> {
    if func_ty.args.len() != args_ty.len() {
        return Err(());
    }

    let instance = func_ty.instantiate(&mut ts.vals);

    for (param_ty, arg_ty) in args_ty.iter().zip(instance.args.iter()) {
        ts.vals.unify_var_var(*param_ty, *arg_ty)?;
    }

    ts.vals.unify_var_var(ret_ty, instance.ret)?;

    Ok(instance)
}
