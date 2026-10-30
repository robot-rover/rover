use std::{collections::VecDeque, iter, mem};

use ena::unify::InPlaceUnificationTable;
use itertools::Itertools;

use crate::{
    ModScope, MultiMapExt, TypingError,
    error::Span,
    indices::CallKey,
    typing::{
        format::{TypeKeyRenderer, TypeRenderer, Types},
        functions::{CallKind, FuncInstance, FuncType},
        scope::{TypeScope, TypeScopeParts},
        types::{Dim, DimKey, Scalar, Type, TypeUnificationError},
    },
};

use super::{
    TypeKey,
    scope::{FuncScope, IndexDelta},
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
        elem_span: Span,
        array_ty: TypeKey,
        array_span: Span,
        len: usize,
    },
    IndexFrom {
        array_ty: TypeKey,
        array_span: Span,
        ret_ty: TypeKey,
        ret_span: Span,
        index: Vec<IndexDelta>,
    },
    Call(CallConstraint<'ast>, CallKey),
}

fn dims_delta(indicies: &Vec<IndexDelta>) -> i32 {
    indicies
        .iter()
        .map(|ik| match ik {
            IndexDelta::Reduce => -1,
            IndexDelta::Keep => 0,
            IndexDelta::New => 1,
        })
        .sum()
}

fn try_lock_dims(
    types: &mut InPlaceUnificationTable<TypeKey>,
    elem: TypeKey,
    elem_span: Span,
    array: TypeKey,
    array_span: Span,
    array_to_elem_delta: i32,
) -> Result<Option<(Vec<DimKey>, Vec<DimKey>)>, TypingError> {
    let [elem_ty, array_ty] = types.probe_many_ref([elem, array]);

    match (elem_ty.dims.clone(), array_ty.dims.clone()) {
        (Some(elem_dims), Some(array_dims)) => Ok(Some((elem_dims, array_dims))),
        (Some(elem_dims), None) => {
            let expected_array_dims = (elem_dims.len() as i32 - array_to_elem_delta)
                .try_into()
                .map_err(|_| {
                    let elem_ty = types.probe_value(elem);
                    TypingError::NotEnoughDims {
                        ty: types.render(elem_ty),
                        ty_is_elem: true,
                        array_to_elem_delta,
                        array_span: array_span.clone(),
                        elem_span: elem_span.clone(),
                    }
                })?;
            let ty = types.context.array(expected_array_dims);
            types
                .unify_var_value(array, ty.clone())
                .expect("ty has no scalar and array has no dims");
            Ok(Some((
                elem_dims.clone(),
                ty.dims.expect("array() returns a type with Some dims"),
            )))
        }
        (None, Some(array_dims)) => {
            let expected_elem_dims = (array_dims.len() as i32 + array_to_elem_delta)
                .try_into()
                .map_err(|_| {
                    let array_ty = types.probe_value(array);
                    TypingError::NotEnoughDims {
                        ty: types.render(array_ty),
                        ty_is_elem: false,
                        array_to_elem_delta,
                        array_span: array_span.clone(),
                        elem_span: elem_span.clone(),
                    }
                })?;
            let ty = types.context.array(expected_elem_dims);
            types
                .unify_var_value(elem, ty.clone())
                .expect("ty has no scalar and elem has no dims");
            Ok(Some((
                ty.dims.expect("array() returns a type with Some dims"),
                array_dims.clone(),
            )))
        }
        (None, None) => Ok(None),
    }
}

pub fn solve_constraints(fs: &mut FuncScope) {
    // TODO: exit when no progress is made
    let mut constraints = mem::take(&mut fs.constraints)
        .into_iter()
        .map(|c| (0, c))
        .collect::<VecDeque<_>>();
    while let Some((constraint_progress, constraint)) = constraints.pop_front() {
        let total_constraints = constraints.len() + 1;
        if constraint_progress == total_constraints {
            println!("Not all constraints were solved!");
            constraints.push_back((0, constraint));
            break;
        }
        match solve_constraint(fs, constraint) {
            Ok(Some(constraint)) => constraints.push_back((total_constraints, constraint)),
            Ok(None) => {}
            Err(err) => fs.errors.push(err),
        }
    }

    fs.constraints = constraints.into_iter().map(|(_, c)| c).collect();
}

// TODO: can all of these be reduced to a type unification?
pub fn solve_constraint<'a>(
    fs: &mut FuncScope<'a, '_>,
    constraint: Constraint<'a>,
) -> Result<Option<Constraint<'a>>, TypingError> {
    match constraint {
        Constraint::ArrayOf {
            elem_ty,
            ref elem_span,
            array_ty,
            ref array_span,
            len,
        } => {
            let ts = fs.as_scope();
            println!(
                "Solving ArrayOf constraint: {:?} = [{:?}]",
                ts.vals.render_key(array_ty),
                ts.vals.render_key(elem_ty)
            );
            // Get references to the types (type key pointees)
            let is_locked = try_lock_dims(
                &mut fs.vals,
                elem_ty,
                elem_span.clone(),
                array_ty,
                array_span.clone(),
                -1,
            )?;

            if let Some((elem_dims, arr_dims)) = is_locked {
                let [elem, array] = fs.vals.probe_many_ref([elem_ty, array_ty]);

                let elem_sk = elem.scalar;
                let array_sk = array.scalar;

                // Now that they are fixed, unify with the element's dims
                let unify_res = elem_dims
                    .iter()
                    .zip_eq(&arr_dims[1..])
                    .map(|(&elem_dim_key, &array_dim_key)| {
                        fs.vals
                            .context
                            .dim
                            .unify_var_var(elem_dim_key, array_dim_key)
                            .is_err()
                    })
                    .collect_vec();

                if unify_res.iter().any(|&b| b) {
                    let [inner, mut outer] = fs.vals.probe_many([elem_ty, array_ty]);
                    outer.dims.as_mut().expect("Dims are locked").remove(0);
                    let err = TypeUnificationError {
                        inner,
                        outer,
                        scalar: false,
                        dimensionality: false,
                        dims: unify_res,
                    };
                    return Err(err
                        .render(&mut fs.vals, elem_span.clone(), array_span.clone())
                        .into());
                }

                // Assumption: the scalars are already unified when the constraint was added
                assert_eq!(
                    fs.vals.context.scalar.find(elem_sk),
                    fs.vals.context.scalar.find(array_sk)
                );

                // Match the array's top dim to the length of the literal
                let outer_dim = fs
                    .vals
                    .context
                    .dim
                    .new_key(Dim::Constant(len.try_into().unwrap()));
                if fs
                    .vals
                    .context
                    .dim
                    .unify_var_var(arr_dims[0], outer_dim)
                    .is_err()
                {
                    let outer = fs.vals.probe_value(array_ty);
                    let mut inner = outer.clone();
                    let inner_dims = inner.dims.as_mut().expect("Dims are locked");
                    inner_dims[0] = outer_dim;
                    let mut dims = vec![false; inner_dims.len()];
                    dims[0] = true;
                    let err = TypeUnificationError {
                        inner,
                        outer,
                        scalar: false,
                        dimensionality: false,
                        dims,
                    };
                    return Err(err
                        .render(&mut fs.vals, array_span.clone(), array_span.clone())
                        .into());
                }

                let ts = fs.as_scope();
                println!(
                    "  solved: {:?} = [{:?}]",
                    ts.vals.render_key(array_ty),
                    ts.vals.render_key(elem_ty)
                );
                Ok(None)
            } else {
                Ok(Some(constraint))
            }
        }
        Constraint::IndexFrom {
            array_ty,
            ref array_span,
            ret_ty,
            ref ret_span,
            ref index,
        } => {
            let ts = fs.as_scope();
            println!(
                "Solving IndexFrom constraint: {:?} = {:?}{:?}",
                ts.vals.render_key(ret_ty),
                ts.vals.render_key(array_ty),
                index
            );
            let delta = dims_delta(&index);
            // TODO unwrap panic
            let is_locked = try_lock_dims(
                &mut fs.vals,
                ret_ty,
                ret_span.clone(),
                array_ty,
                array_span.clone(),
                delta,
            )?;

            if let Some((elem_dims, array_dims)) = is_locked {
                let [ret, array] = fs.vals.probe_many_ref([ret_ty, array_ty]);

                let ret_sk = ret.scalar;
                let array_sk = array.scalar;

                // Now that they are fixed, unify the dims
                let mut arr_dims_problems = vec![];
                let mut arr_it = array_dims.into_iter();
                let mut ret_it = elem_dims.into_iter();

                let reason = "try_lock_dimms was called with delta";
                for index_type in index.iter() {
                    match index_type {
                        IndexDelta::Reduce => {
                            arr_it.next().expect(reason);
                            let dk = fs.vals.context.dim.new_key(Dim::Top);
                            arr_dims_problems.push((false, dk));
                        }
                        IndexDelta::New => {
                            ret_it.next().expect(reason);
                        }
                        IndexDelta::Keep => {
                            let a = arr_it.next().expect(reason);
                            let r = ret_it.next().expect(reason);
                            let problem = fs.vals.context.dim.unify_var_var(a, r).is_err();
                            arr_dims_problems.push((problem, r));
                        }
                    }
                }

                if arr_dims_problems.iter().any(|&(p, _dk)| p) {
                    let inner = fs.vals.probe_value(array_ty);
                    let (dims, outer_dims) = arr_dims_problems.into_iter().unzip();
                    let outer = Type {
                        scalar: inner.scalar,
                        dims: Some(outer_dims),
                    };
                    let err = TypeUnificationError {
                        inner,
                        outer,
                        scalar: false,
                        dimensionality: false,
                        dims,
                    };
                    return Err(err
                        .render(&mut fs.vals, array_span.clone(), ret_span.clone())
                        .into());
                }

                // Assumption: the scalars are already unified when the constraint was added
                assert_eq!(
                    fs.vals.context.scalar.find(ret_sk),
                    fs.vals.context.scalar.find(array_sk)
                );

                let ts = fs.as_scope();
                println!(
                    "  solved: {:?} = {:?}{:?}",
                    ts.vals.render_key(ret_ty),
                    ts.vals.render_key(array_ty),
                    index
                );
                Ok(None)
            } else {
                Ok(Some(constraint))
            }
        }
        Constraint::Call(ref call_constraint, call_key) => {
            let CallConstraint {
                func,
                args_ty,
                ret_ty,
            } = call_constraint;
            let ms = fs.ms;
            let ty_scope = fs.as_scope();
            let inst = ty_scope.vals.render_func(&FuncInstance {
                args: args_ty.clone(),
                generics: Vec::new(),
                dims: Vec::new(),
                ret: *ret_ty,
            });
            println!("Solving call constraint for {}{:?}", func, inst);
            if let Ok(call_kind) = solve_call(ms, fs.as_scope(), func, args_ty, ret_ty) {
                assert!(fs.calls[call_key].replace(call_kind).is_none());
                println!("  solved");
                Ok(None)
            } else {
                Ok(Some(constraint))
            }
        }
    }
}

// TODO: This TypeScopeParts could just be a `vals` borrow
pub fn solve_call<'a, 'ast, 'n>(
    ms: &'a ModScope<'ast>,
    mut ty_scope: TypeScopeParts<'a, 'ast>,
    func: &'n str,
    args_ty: &'a Vec<TypeKey>,
    ret_ty: &'a TypeKey,
) -> Result<CallKind<'n>, ()> {
    let mut valid_funcs = Vec::new();
    let mut valid_vectored_funcs = Vec::new();

    for &func_key in ms.function_vis.get_iter(func) {
        let (_func_kind, func_ty) = &ms.functions[func_key];
        println!("  trying {func}{:?}", Types(func_ty));
        if func_ty.args.len() != args_ty.len() {
            continue;
        }

        let arg_zip = args_ty
            .iter()
            .zip(func_ty.args.iter().map(|(_name, arg_ty)| arg_ty));
        let ret_zip = iter::once((ret_ty, &func_ty.ret));
        let mut dim_deltas = Vec::new();
        for (&arg_tk, param_ty) in arg_zip.chain(ret_zip) {
            println!(
                "arg: {:?}, param: {:?}",
                ty_scope.vals.render_key(arg_tk),
                param_ty
            );
            let arg_ty = ty_scope.vals.probe_value(arg_tk);
            if let Some(arg_dims) = &arg_ty.dims {
                let param_dims = param_ty
                    .dims
                    .as_ref()
                    .expect("Function arg/ret types have defined dimensionality");
                dim_deltas.push(arg_dims.len() as i64 - param_dims.len() as i64);
            }
        }
        dim_deltas.sort();

        match dim_deltas
            .into_iter()
            .dedup()
            .collect::<Vec<_>>()
            .as_slice()
        {
            [] | [0] => ty_scope.scoped_borrow(|ts| {
                if unify_fn_call(ts, func_ty, args_ty, *ret_ty).is_some() {
                    valid_funcs.push(func_key);
                }
            }),
            &[delta] if delta > 0 => ty_scope.scoped_borrow(|ts| {
                if unify_vectored_fn_call(ts, func_ty, args_ty, *ret_ty, delta as usize).is_some() {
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
            let instance = unify_fn_call(ty_scope, only, args_ty, *ret_ty).unwrap();
            let call_kind = CallKind::ModuleFn {
                key,
                generics: instance.generics,
                dims: instance.dims,
                vec_dims: 0,
            };

            return Ok(call_kind);
        }
        _ => {
            return Err(());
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
            let instance = unify_vectored_fn_call(ty_scope, only, args_ty, *ret_ty, delta).unwrap();
            let call_kind = CallKind::ModuleFn {
                key,
                generics: instance.generics,
                dims: instance.dims,
                vec_dims: delta,
            };
            return Ok(call_kind);
        }
        _ => {
            return Err(());
        }
    }

    let constraint_has_ty_var = args_ty.iter().chain(iter::once(ret_ty)).any(|ty_key| {
        let ty = ty_scope.vals.probe_value(*ty_key);
        let sc = ty_scope.vals.context.scalar.probe_value(ty.scalar);
        matches!(sc, Scalar::TyVar(_))
    });
    if constraint_has_ty_var {
        // TODO: don't clone here
        return Ok(CallKind::Contract(CallConstraint {
            func,
            args_ty: args_ty.to_owned(),
            ret_ty: ret_ty.to_owned(),
        }));
    } else {
        panic!("No matching function found for call to {}", func);
    }
}

fn unify_vectored_fn_call<'ast>(
    mut ts: TypeScopeParts,
    func_ty: &FuncType<&'ast str>,
    args_ty: &[TypeKey],
    ret_ty: TypeKey,
    vectored_dims: usize,
) -> Option<FuncInstance> {
    if func_ty.args.len() != args_ty.len() {
        return None;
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
            .unify_var_var(param_ty.scalar, arg_ty.scalar)
            .ok()?;

        match (param_ty.dims, arg_ty.dims) {
            (Some(param_dims), Some(arg_dims)) => {
                for (param_dim, arg_dim) in
                    param_dims.iter().zip(arg_dims.iter().skip(vectored_dims))
                {
                    ts.vals
                        .context
                        .dim
                        .unify_var_var(*param_dim, *arg_dim)
                        .ok()?;
                }
            }
            (None, Some(arg_dims)) => {
                let new_param_ty = Type {
                    scalar: param_ty.scalar,
                    dims: Some(arg_dims[vectored_dims..].to_vec()),
                };
                ts.vals.unify_var_value(*param_tk, new_param_ty).ok()?;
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
                ts.vals.unify_var_value(*arg_tk, new_arg_ty).ok()?;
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
                .unify_var_var(ty.dims.unwrap()[vectored_dim_idx], vectored_dim_key)
                .ok()?;
        }
    }

    Some(instance)
}

fn unify_fn_call<'ast>(
    mut ts: TypeScopeParts,
    func_ty: &FuncType<&'ast str>,
    args_ty: &[TypeKey],
    ret_ty: TypeKey,
) -> Option<FuncInstance> {
    if func_ty.args.len() != args_ty.len() {
        return None;
    }

    let instance = func_ty.instantiate(&mut ts.vals);

    for (param_ty, arg_ty) in args_ty.iter().zip(instance.args.iter()) {
        ts.vals.unify_var_var(*param_ty, *arg_ty).ok()?;
    }

    ts.vals.unify_var_var(ret_ty, instance.ret).ok()?;

    Some(instance)
}
