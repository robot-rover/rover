use std::{cmp::min, collections::VecDeque, iter, mem};

use ena::unify::{InPlaceUnificationTable, UnifyValue};
use index_vec::IndexVec;
use itertools::Itertools;

use crate::{
    ModScope, MultiMapExt, NotEnoughDimsReason, TypeUnificationError, TypingError, TypingResult, error::Span, indices::CallKey, parser::ast::Ident, typing::{
        format::{TypeKeyRenderer, Types}, functions::{CallKind, FuncInstance, FuncType}, scope::{TypeScope, TypeScopeParts}, types::{Dim, DimKey, DimPrio, Priority, Scalar, Type},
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
pub struct MergeConstraint<T> {
    pub inputs: Vec<(T, Span)>,
    pub output: T,
    pub output_span: Span,
}

impl<T> MergeConstraint<T> {
    pub fn new(output: T, output_span: Span) -> Self {
        Self {
            inputs: Vec::new(),
            output,
            output_span,
        }
    }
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
        index: Vec<(IndexDelta, Span)>,
    },
    Call(CallConstraint<'ast>, CallKey),
    Merge(MergeConstraint<TypeKey>),
    MergeDim(MergeConstraint<(DimKey, TypeKey)>, usize),
}

fn dims_delta(indicies: &Vec<(IndexDelta, Span)>) -> i32 {
    indicies
        .iter()
        .map(|(ik, _s)| match ik {
            IndexDelta::Reduce => -1,
            IndexDelta::Keep => 0,
            IndexDelta::New => 1,
        })
        .sum()
}

fn try_lock_dims(
    types: &mut InPlaceUnificationTable<TypeKey>,
    elem: TypeKey,
    array: TypeKey,
    array_to_elem_delta: i32,
) -> Result<Option<(Vec<DimKey>, Vec<DimKey>)>, bool> {
    let [elem_ty, array_ty] = types.probe_many_ref([elem, array]);

    let (set_dims, is_elem) = match (elem_ty.dims.clone(), array_ty.dims.clone()) {
        (Some(elem_dims), Some(array_dims)) => return Ok(Some((elem_dims, array_dims))),
        (None, None) => return Ok(None),
        (Some(elem_dims), None) => (elem_dims, true),
        (None, Some(array_dims)) => (array_dims, false),
    };

    let to_lock_ty = if is_elem { array } else { elem };

    let num_dims_i32 = set_dims.len() as i32 + if is_elem { -1 } else { 1 } * array_to_elem_delta;
    let num_dims_u8 = num_dims_i32.try_into().map_err(|_| is_elem)?;
    let ty = types.context.array(num_dims_u8);
    let ty_dims = ty.dims.clone().expect("Array returns initialized dims");
    types
        .unify_var_value(to_lock_ty, ty)
        .expect("ty has no scalar and elem has no dims");
    Ok(Some(match is_elem {
        true => (set_dims, ty_dims),
        false => (ty_dims, set_dims),
    }))
}

pub fn solve_constraints(fs: &mut FuncScope) {
    let mut progress = 0;
    let mut constraints = mem::take(&mut fs.constraints)
        .into_iter()
        .map(|c| (progress, c))
        .collect::<VecDeque<_>>();
    while let Some((constraint_progress, constraint)) = constraints.pop_front() {
        let res = solve_constraint(fs, &constraint);
        match res {
            Ok(ConstraintResolve::Keep) | Ok(ConstraintResolve::KeepProgress) => {
                if matches!(res, Ok(ConstraintResolve::KeepProgress)) { progress += 1 };
                constraints.push_back((progress, constraint));
            }
            Ok(ConstraintResolve::Done) => progress += 1,
            Ok(ConstraintResolve::Replace(new)) => {
                progress += 1;
                constraints.extend(new.into_iter().map(|c| (progress, c)));
            }
            Err(err) => fs.errors.push(err),
        }
        if constraint_progress == progress {
            println!("Not all constraints were solved!");
            break;
        }
    }

    fs.constraints = constraints.into_iter().map(|(_, c)| c).collect();
}

enum ConstraintResolve<'ast> {
    Done,
    Keep,
    Replace(Vec<Constraint<'ast>>),
    KeepProgress,
}

// TODO: can all of these be reduced to a type unification?
fn solve_constraint<'a, 'b>(
    fs: &mut FuncScope<'a, '_>,
    constraint: &'b Constraint<'a>,
) -> TypingResult<ConstraintResolve<'a>> {
    match *constraint {
        Constraint::ArrayOf {
            elem_ty,
            elem_span: _,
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
            let is_locked =
                try_lock_dims(&mut fs.vals, elem_ty, array_ty, -1).map_err(|set_is_elem| {
                    assert!(
                        !set_is_elem,
                        "array_to_elem_delta is negative, should be unreachable"
                    );
                    let ty = fs.vals.render_key(array_ty);
                    TypingError::NotEnoughDims {
                        ty,
                        needed_dims: 1,
                        span: array_span.clone(),
                        reason: NotEnoughDimsReason::ArrayLiteral,
                    }
                })?;

            if let Some((elem_dims, _arr_dims)) = is_locked {
                let elem = fs.vals.probe_value_ref(elem_ty);

                let scalar = elem.scalar;
                let mut expected_array_dims = vec![fs.vals.context.dim.new_key(Dim::Constant(
                    len.try_into().expect("Array literal too big"),
                ).into())];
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
                Ok(ConstraintResolve::Done)
            } else {
                Ok(ConstraintResolve::Keep)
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
            let delta = dbg!(dims_delta(&index));
            let needed_arr_dims = index
                .iter()
                .filter(|(idx, _s)| matches!(*idx, IndexDelta::Keep | IndexDelta::Reduce))
                .count();
            let needed_ret_dims = index
                .iter()
                .filter(|(idx, _s)| matches!(*idx, IndexDelta::Keep | IndexDelta::New))
                .count();

            let is_locked =
                try_lock_dims(&mut fs.vals, ret_ty, array_ty, delta).map_err(|set_is_elem| {
                    let (ty_key, needed_dims, span) = match set_is_elem {
                        true => (ret_ty, needed_ret_dims as u8, ret_span.clone()),
                        false => (array_ty, needed_arr_dims as u8, array_span.clone()),
                    };
                    let ty = fs.vals.render_key(ty_key);
                    let reason = NotEnoughDimsReason::Indexing {
                        is_source: !set_is_elem,
                    };
                    TypingError::NotEnoughDims {
                        ty,
                        needed_dims,
                        span,
                        reason,
                    }
                })?;

            if let Some((elem_dims, array_dims)) = dbg!(is_locked) {
                if array_dims.len() < needed_arr_dims {
                    let ty = fs.vals.render_key(array_ty);
                    let reason = NotEnoughDimsReason::Indexing { is_source: true };
                    return Err(TypingError::NotEnoughDims {
                        ty,
                        needed_dims: needed_arr_dims as u8,
                        span: array_span.clone(),
                        reason,
                    });
                }

                if elem_dims.len() < needed_ret_dims {
                    let ty = fs.vals.render_key(ret_ty);
                    let reason = NotEnoughDimsReason::Indexing { is_source: false };
                    return Err(TypingError::NotEnoughDims {
                        ty,
                        needed_dims: needed_ret_dims as u8,
                        span: ret_span.clone(),
                        reason,
                    });
                }

                let scalar = fs.vals.probe_value_ref(array_ty).scalar;

                // Now that they are fixed, unify the dims
                let mut arr_it = array_dims.into_iter();

                let reason = "Length is checked above";
                let expected_elem_dims = index
                    .iter()
                    .flat_map(|(index_type, _s)| match index_type {
                        IndexDelta::New => Some(fs.vals.context.dim.new_key(DimPrio::Top)),
                        IndexDelta::Keep => Some(arr_it.next().expect(reason)),
                        IndexDelta::Reduce => {
                            arr_it.next().expect(reason);
                            None
                        }
                    })
                    .collect_vec();

                let expected_elem_ty = Type {
                    scalar,
                    dims: Some(expected_elem_dims),
                };

                fs.vals
                    .unify_var_value(ret_ty, expected_elem_ty)
                    .map_err(|e| e.render(&mut fs.vals, ret_span.clone(), array_span.clone()))?;

                println!(
                    "  solved: {:?} = {:?}{:?}",
                    fs.vals.render_key(ret_ty),
                    fs.vals.render_key(array_ty),
                    index
                );
                Ok(ConstraintResolve::Done)
            } else {
                Ok(ConstraintResolve::Keep)
            }
        }
        Constraint::Call(ref call_constraint, call_key) => {
            let ms = fs.ms;
            let ty_scope = fs.as_scope();
            let inst = ty_scope.vals.render_func(&FuncInstance {
                args: call_constraint.args_ty.clone(),
                generics: Vec::new(),
                dims: IndexVec::new(),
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
                Ok(ConstraintResolve::Done)
            } else {
                Ok(ConstraintResolve::Keep)
            }
        }
        Constraint::Merge(ref merge_constraint) => {
            let merge_keys = merge_constraint
                .inputs
                .iter()
                .map(|(tk, _span)| *tk)
                .chain(iter::once(merge_constraint.output))
                .map(|tk| {
                    let sk = fs.vals.probe_value_ref(tk).scalar;
                    fs.vals.context.scalar.find(sk)
                })
                .collect_vec();
            assert!(merge_keys.iter().all_equal(), "{:?}", merge_keys);

            if merge_constraint.inputs.is_empty() {
                return Ok(ConstraintResolve::Done);
            };

            let output_dims = fs
                .vals
                .probe_value_ref(merge_constraint.output)
                .dims
                .clone();
            let n_input_dims = merge_constraint
                .inputs
                .iter()
                .enumerate()
                .map(|(idx, (tk, _span))| {
                    fs.vals
                        .probe_value_ref(*tk)
                        .dims
                        .as_ref()
                        .map(|v| (idx, v.len()))
                })
                .flatten()
                .next();

            // If there is a conflict, it will be handled by the unification below
            let mut get_dim_keys =
                |n_dims, ty_key: TypeKey, inner_span| -> Result<_, TypingError> {
                    let dims = (0..n_dims)
                        .map(|_| fs.vals.context.dim.new_key(DimPrio::Top))
                        .collect_vec();
                    let scalar = fs.vals.context.scalar.new_key(Scalar::Top);
                    let ty = Type {
                        scalar,
                        dims: Some(dims.clone()),
                    };
                    fs.vals.unify_var_value(ty_key, ty).map_err(|e| {
                        e.render(
                            &mut fs.vals,
                            inner_span,
                            merge_constraint.output_span.clone(),
                        )
                    })?;
                    Ok(dims)
                };

            let output_dims = if let Some(val) = output_dims {
                val
            } else if let Some((input_idx, n_dims)) = n_input_dims {
                get_dim_keys(
                    n_dims,
                    merge_constraint.output,
                    merge_constraint.inputs[input_idx].1.clone(),
                )?
            } else {
                return Ok(ConstraintResolve::Keep);
            };

            let input_dims = merge_constraint
                .inputs
                .iter()
                .map(|(tk, span)| get_dim_keys(output_dims.len(), *tk, span.clone()))
                .collect::<Result<Vec<Vec<DimKey>>, _>>()?;

            let mut input_iters = input_dims.into_iter().map(|v| v.into_iter()).collect_vec();
            let merge_dims = output_dims
                .into_iter()
                .enumerate()
                .map(|(dim_idx, output_dk)| {
                    let output = (output_dk, merge_constraint.output);
                    let input_dims = input_iters.iter_mut().map(|it| {
                        it.next()
                            .expect("Each input_dim is the same length as output_dims")
                    });
                    let inputs = input_dims
                        .zip_eq(&merge_constraint.inputs)
                        .map(|(dim, (tk, span))| ((dim, *tk), span.clone()))
                        .collect();
                    Constraint::MergeDim(
                        MergeConstraint {
                            inputs,
                            output,
                            output_span: merge_constraint.output_span.clone(),
                        },
                        dim_idx,
                    )
                })
                .collect_vec();

            Ok(ConstraintResolve::Replace(merge_dims))
        }
        // TODO: Under what conditions can this constraint be `Done`?
        Constraint::MergeDim(ref merge_constraint, dim_idx) => {
            let mut made_progress = false;

            let output_key = merge_constraint.output.0;
            let output_dim = fs.vals.context.dim.probe_value(output_key);

            let input_dim = merge_constraint.inputs.iter().map(|((dk, _tk), _sp)| {
                fs.vals.context.dim.probe_value(*dk)
            }).try_fold(DimPrio::Top, |l, r| {
                DimPrio::unify_values(&l, &r, &mut ())
            });

            let to_inputs = match output_dim {
                DimPrio::Top | DimPrio::Dynamic => None,
                DimPrio::Constant(_, _) | DimPrio::Variable(_, _)
                    => Some(output_dim),
            };
            if let Some(dim) = to_inputs {
                for ((dk, tk), sp) in merge_constraint.inputs.iter() {
                    let initial_dim = fs.vals.context.dim.probe_value(*dk);
                    fs.vals.context.dim.unify_var_value(*dk, dim).map_err(|()| {
                        let e = TypeUnificationError {
                            inner: *tk,
                            outer: merge_constraint.output.1,
                            scalar: false,
                            dimensionality: false,
                            dims: vec![dim_idx],
                        };
                        e.deref(&mut fs.vals)
                        .render(&mut fs.vals, sp.clone(), merge_constraint.output_span.clone())
                    })?;
                    made_progress |= fs.vals.context.dim.probe_value(*dk) != initial_dim;
                }
            }

            let to_output = match input_dim {
                Ok(DimPrio::Top) => None,
                Ok(d @ DimPrio::Constant(_, _)) | Ok(d @ DimPrio::Variable(_, _))
                    => Some(d.max_priority(Priority::Assignment)),
                Ok(DimPrio::Dynamic) | Err(_) => Some(DimPrio::Dynamic),
            };
            if let Some(dim) = to_output {
                let initial_dim = fs.vals.context.dim.probe_value(merge_constraint.output.0);
                fs.vals.context.dim.unify_var_value(merge_constraint.output.0, dim).map_err(|()| {
                    // TODO: this could be better
                    let outer = fs.vals.probe_value(merge_constraint.output.1);
                    let mut inner = outer.clone();
                    let dk = fs.vals.context.dim.new_key(dim);
                    inner.dims.as_mut().expect("Dims must be locked by now")[dim_idx] = dk;
                    let e = TypeUnificationError {
                        inner,
                        outer,
                        scalar: false,
                        dimensionality: false,
                        dims: vec![dim_idx],
                    };
                    let sp = &merge_constraint.output_span;
                    e.render(&mut fs.vals, sp.clone(), sp.clone())
                })?;
                made_progress |= fs.vals.context.dim.probe_value(merge_constraint.output.0) != initial_dim;
            }

            let input_share = match to_output {
                None | Some(DimPrio::Top) | Some(DimPrio::Dynamic) => None,
                Some(d @ DimPrio::Constant(_, _)) | Some(d @ DimPrio::Variable(_, _))
                    => Some(d.max_priority(Priority::Sibling)),
            };
            if let Some(dim) = input_share {
                for ((dk, tk), sp) in merge_constraint.inputs.iter() {
                    let initial_dim = fs.vals.context.dim.probe_value(*dk);
                    fs.vals.context.dim.unify_var_value(*dk, dim).map_err(|()| {
                        let e = TypeUnificationError {
                            inner: *tk,
                            outer: merge_constraint.output.1,
                            scalar: false,
                            dimensionality: false,
                            dims: vec![dim_idx],
                        };
                        e.deref(&mut fs.vals)
                        .render(&mut fs.vals, sp.clone(), merge_constraint.output_span.clone())
                    })?;
                    made_progress |= fs.vals.context.dim.probe_value(*dk) != initial_dim;
                }
            }

            if made_progress {
                Ok(ConstraintResolve::KeepProgress)
            } else {
                Ok(ConstraintResolve::Keep)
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

    dbg!(&ts.dims);
    let instance = func_ty.instantiate(&mut ts);
    dbg!(ts.vals.render_func(&instance));

    let vectored_dim_keys = iter::repeat_with(|| ts.vals.context.dim.new_key(DimPrio::Top))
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
