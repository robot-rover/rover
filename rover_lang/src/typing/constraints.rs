use std::{collections::VecDeque, iter, mem};

use ena::unify::InPlaceUnificationTable;
use itertools::Itertools;

use crate::{
    ModScope, MultiMapExt, TypingError, TypingResult,
    error::Span,
    indices::CallKey,
    parser::ast::Ident,
    typing::{
        format::{TypeKeyRenderer, TypeRenderer, Types},
        functions::{CallKind, FuncInstance, FuncType},
        scope::{TypeScope, TypeScopeParts},
        types::{Dim, DimKey, Scalar, Type},
    },
};

use super::{
    TypeKey,
    scope::{FuncScope, IndexDelta},
};

#[derive(Clone, Debug)]
pub struct CallConstraint<'ast> {
    pub func: &'ast Ident,
    pub args_ty: Vec<TypeKey>,
    pub args_span: Vec<Span>,
    pub ret_ty: TypeKey,
    pub ret_span: Span,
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
) -> TypingResult<Option<(Vec<DimKey>, Vec<DimKey>)>> {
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
) -> TypingResult<Option<Constraint<'a>>> {
    match constraint {
        Constraint::ArrayOf {
            elem_ty,
            ref elem_span,
            array_ty,
            ref array_span,
            len,
        } => {
            println!(
                "Solving ArrayOf constraint: {:?} = [{:?}]",
                fs.vals.render_key(array_ty),
                fs.vals.render_key(elem_ty)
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

            if let Some((elem_dims, _arr_dims)) = is_locked {
                let elem = fs.vals.probe_value_ref(elem_ty);

                let scalar = elem.scalar;
                let mut expected_array_dims = vec![fs.vals.context.dim.new_key(Dim::Constant(
                    len.try_into().expect("Array literal too big"),
                ))];
                expected_array_dims.extend(elem_dims);

                let expected_array_ty = Type {
                    scalar,
                    dims: Some(expected_array_dims),
                };

                fs.vals
                    .unify_var_value(array_ty, expected_array_ty)
                    // TODO: give the span of the elements instead?
                    .map_err(|e| e.render(&mut fs.vals, array_span.clone(), 0..0))?;

                println!(
                    "  solved: {:?} = [{:?}]",
                    fs.vals.render_key(array_ty),
                    fs.vals.render_key(elem_ty)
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
            println!(
                "Solving IndexFrom constraint: {:?} = {:?}{:?}",
                fs.vals.render_key(ret_ty),
                fs.vals.render_key(array_ty),
                index
            );
            let delta = dims_delta(&index);
            let is_locked = try_lock_dims(
                &mut fs.vals,
                ret_ty,
                ret_span.clone(),
                array_ty,
                array_span.clone(),
                delta,
            )?;

            if let Some((elem_dims, _array_dims)) = is_locked {
                let ret = fs.vals.probe_value_ref(ret_ty);

                let scalar = ret.scalar;

                // Now that they are fixed, unify the dims
                let mut ret_it = elem_dims.into_iter();

                // TODO: this reason is bunk
                // try compiling val i: float = 0.0[.]
                let reason = "try_lock_dimms was called with delta";
                let expected_array_dims = index
                    .iter()
                    .flat_map(|index_type| match index_type {
                        IndexDelta::Reduce => Some(fs.vals.context.dim.new_key(Dim::Top)),
                        IndexDelta::Keep => Some(ret_it.next().expect(reason)),
                        IndexDelta::New => {
                            ret_it.next().expect(reason);
                            None
                        }
                    })
                    .collect_vec();

                let expected_array_ty = Type {
                    scalar,
                    dims: Some(expected_array_dims),
                };

                fs.vals
                    .unify_var_value(array_ty, expected_array_ty)
                    .map_err(|e| e.render(&mut fs.vals, array_span.clone(), ret_span.clone()))?;

                println!(
                    "  solved: {:?} = {:?}{:?}",
                    fs.vals.render_key(ret_ty),
                    fs.vals.render_key(array_ty),
                    index
                );
                Ok(None)
            } else {
                Ok(Some(constraint))
            }
        }
        Constraint::Call(ref call_constraint, call_key) => {
            let ms = fs.ms;
            let ty_scope = fs.as_scope();
            let inst = ty_scope.vals.render_func(&FuncInstance {
                args: call_constraint.args_ty.clone(),
                generics: Vec::new(),
                dims: Vec::new(),
                ret: call_constraint.ret_ty,
            });
            println!(
                "Solving call constraint for {}{:?}",
                call_constraint.func.name.as_str(),
                inst
            );
            if let Some(call_kind) = solve_call(ms, fs.as_scope(), call_constraint)? {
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
    call_constraint: &CallConstraint<'n>,
) -> TypingResult<Option<CallKind<'n>>> {
    let mut valid_funcs = Vec::new();
    let mut valid_vectored_funcs = Vec::new();

    for &func_key in ms.function_vis.get_iter(call_constraint.func.name.as_str()) {
        let (_func_kind, func_ty) = &ms.functions[func_key];
        println!(
            "  trying {}{:?}",
            call_constraint.func.name.as_str(),
            Types(func_ty)
        );
        if func_ty.args.len() != call_constraint.args_ty.len() {
            continue;
        }

        let arg_zip = call_constraint
            .args_ty
            .iter()
            .zip(func_ty.args.iter().map(|(_name, arg_ty)| arg_ty));
        let ret_zip = iter::once((&call_constraint.ret_ty, &func_ty.ret));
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
                if unify_fn_call(ts, func_ty, call_constraint).is_ok() {
                    valid_funcs.push(func_key);
                }
            }),
            &[delta] if delta > 0 => ty_scope.scoped_borrow(|ts| {
                if unify_vectored_fn_call(ts, func_ty, call_constraint, delta as usize).is_ok() {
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
            println!(
                "  unifying with function: {}{:?}",
                call_constraint.func.name.as_str(),
                Types(only)
            );
            let instance = unify_fn_call(ty_scope, only, call_constraint)?;
            let call_kind = CallKind::ModuleFn {
                key,
                generics: instance.generics,
                dims: instance.dims,
                vec_dims: 0,
            };

            return Ok(Some(call_kind));
        }
        _ => {
            return Ok(None);
        }
    }

    match valid_vectored_funcs.as_slice() {
        &[] => {}
        &[(key, delta)] => {
            let (_func_kind, only) = &ms.functions[key];
            println!(
                "  solved with vectored function: {}{:?}{{{delta}}}",
                call_constraint.func.name.as_str(),
                Types(only)
            );
            let instance = unify_vectored_fn_call(ty_scope, only, call_constraint, delta)?;
            let call_kind = CallKind::ModuleFn {
                key,
                generics: instance.generics,
                dims: instance.dims,
                vec_dims: delta,
            };
            return Ok(Some(call_kind));
        }
        _ => {
            return Ok(None);
        }
    }

    let constraint_has_ty_var = call_constraint
        .args_ty
        .iter()
        .chain(iter::once(&call_constraint.ret_ty))
        .any(|ty_key| {
            let ty = ty_scope.vals.probe_value(*ty_key);
            let sc = ty_scope.vals.context.scalar.probe_value(ty.scalar);
            matches!(sc, Scalar::TyVar(_))
        });
    if constraint_has_ty_var {
        // TODO: don't clone here
        Ok(Some(CallKind::Contract(call_constraint.clone())))
    } else {
        Err(TypingError::NoMatchingFunction(
            call_constraint.ret_span.clone(),
            call_constraint.func.clone(),
        ))
    }
}

fn unify_vectored_fn_call<'ast>(
    mut ts: TypeScopeParts,
    func_ty: &FuncType<&'ast Ident>,
    call_constraint: &CallConstraint<'ast>,
    vectored_dims: usize,
) -> TypingResult<FuncInstance> {
    let CallConstraint {
        func,
        args_ty,
        args_span,
        ret_ty,
        ret_span,
    } = call_constraint;

    if func_ty.args.len() != args_ty.len() {
        return Err(TypingError::WrongNumberOfArgs {
            span: ret_span.clone(),
            function: (*func).clone(),
            args: args_ty.len(),
            params: func_ty.args.len(),
        });
    }

    let instance = func_ty.instantiate(&mut ts.vals);

    let vectored_dim_keys = iter::repeat_with(|| ts.vals.context.dim.new_key(Dim::Top))
        .take(vectored_dims)
        .collect_vec();

    for ((arg_tk, arg_span), param_tk) in args_ty
        .iter()
        .zip_eq(args_span)
        .zip_eq(instance.args.iter())
        .chain(iter::once(((ret_ty, ret_span), &instance.ret)))
    {
        let param_ty = ts.vals.probe_value(*param_tk);

        let param_dims = param_ty
            .dims
            .expect("Function args/return always have known dimensionality");
        let mut expected_arg_dims = vectored_dim_keys.clone();
        expected_arg_dims.extend(param_dims);

        let expected_arg_ty = Type {
            scalar: param_ty.scalar,
            dims: Some(expected_arg_dims),
        };

        // TODO: Might want to swap the inner/outer for ret?
        ts.vals
            .unify_var_value(*arg_tk, expected_arg_ty)
            .map_err(|e| e.render(ts.vals, arg_span.clone(), func.span.clone()))?;
    }

    Ok(instance)
}

fn unify_fn_call<'ast>(
    ts: TypeScopeParts,
    func_ty: &FuncType<&'ast Ident>,
    call_constraint: &CallConstraint<'ast>,
) -> TypingResult<FuncInstance> {
    unify_vectored_fn_call(ts, func_ty, call_constraint, 0)
}
