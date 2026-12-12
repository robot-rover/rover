use crate::{
    TypingError,
    error::Span,
    parser::ast::*,
    typing::{
        constraints::{CallConstraint, MergeConstraint},
        scope::TypeScope,
        types::{ResolvedType, TypeUnificationError},
        variable::PreVariableRef,
    },
};

use super::{
    constraints::Constraint,
    scope::{BlockScope, FuncScope, ModScope},
    types::{Dim, Scalar, Type, TypeKey},
};

fn handle_result(
    result: Result<(), TypeUnificationError<Type>>,
    fs: &mut FuncScope,
    inner_span: &Span,
    outer_span: &Span,
) {
    if let Err(err) = result {
        fs.errors.push(
            err.render(&mut fs.vals, inner_span.clone(), outer_span.clone())
                .into(),
        );
    }
}

pub fn visit_function<'ast, 'm>(
    mc: &'m ModScope<'ast>,
    func: &'ast FuncDef,
) -> FuncScope<'ast, 'm> {
    println!("Typechecking {:?}", func.name);
    let mut fs = FuncScope::new(mc);
    let func_ty = fs.as_scope().parse_func_type(func);

    for (idx, ident) in func_ty.generics.iter().enumerate() {
        fs.as_scope()
            .new_parsed_type(&ident.name, Scalar::ty_var(idx));
    }

    for (idx, ident) in func_ty.named_dims.iter_enumerated() {
        let key = fs.dims.push(Some(ident.name.as_str()));
        assert_eq!(key, idx);
        fs.as_scope().new_parsed_dim(&ident.name, idx);
    }

    for (name, typ) in &func_ty.args {
        let type_key = fs.as_scope().resolved_key(&typ);
        let var_key = fs.locals.push((type_key, (*name).clone(), None));
        fs.as_scope()
            .new_value(name, type_key, PreVariableRef::Local(var_key));
    }
    assert!(
        fs.locals.len() == func.args.len(),
        "Assuming elsewhere that the first local entries are args"
    );

    let dim_ty = fs
        .as_scope()
        .resolved_key(&ResolvedType::scalar(Scalar::Integral));
    for &name in &func_ty.named_dims {
        fs.locals.push((dim_ty, name.clone(), None));
    }
    assert!(
        fs.locals.len() == func.args.len() + func_ty.named_dims.len(),
        "Assuming elsewhere that second local entries are dims"
    );

    let ret_type = fs.as_scope().resolved_key(&func_ty.ret);
    fs.vals
        .unify_var_var(fs.ret_merge.output, ret_type)
        .expect("ret_merge is fresh");
    fs.ret_merge.output_span = func
        .ret_type
        .as_ref()
        .map(|ts| ts.span.clone())
        .unwrap_or(func.name.span.clone());

    visit_block(&mut fs.init_block(), &func.body);

    fs
}

fn visit_block<'ast, 'm, 'f>(bc: &mut BlockScope<'ast, 'm, 'f>, block: &'ast [Statement]) {
    for stmt in block {
        visit_stmt(bc, stmt);
    }
}

fn visit_stmt<'ast, 'm, 'f>(bc: &mut BlockScope<'ast, 'm, 'f>, stmt: &'ast Statement) {
    match &stmt.body {
        StatementBody::VarDef(var_def) => {
            let mut ts = bc.as_scope();
            let type_key = if let Some(type_sig) = var_def.typ.as_ref() {
                let res_ty = ts.parse_type_sig(type_sig, true, true);
                let res_tk = ts.vals.new_key(res_ty);
                res_tk
            } else {
                let ty = ts.vals.context.top();
                ts.typed_key(ty)
            };
            let def_key = type_check_expr(&var_def.value, bc, false);
            let (merge, def_unifier) = if var_def.is_val {
                (None, type_key)
            } else {
                let mut merge = MergeConstraint::new(type_key, var_def.name.span.clone());
                merge.inputs.push((def_key, var_def.value.span.clone()));
                let target_sk = bc.fs.vals.probe_value_ref(type_key).scalar;
                let target = Type {
                    scalar: target_sk,
                    dims: None,
                };
                let target_key = bc.fs.vals.new_key(target);
                (Some(merge), target_key)
            };

            let res = bc.fs.vals.unify_var_var(def_unifier, def_key);
            handle_result(res, &mut bc.fs, &var_def.value.span, &var_def.name.span);
            let slot = bc.fs.locals.push((type_key, var_def.name.clone(), merge));

            assert!(var_def.var_key.replace(Some(slot)).is_none());
            bc.as_scope()
                .new_value(&var_def.name, type_key, PreVariableRef::Local(slot));
        }
        StatementBody::Void(expression) => {
            type_check_expr(expression, bc, false);
        }
        StatementBody::Assign(assign) => {
            // TODO: ensure this is an lvalue
            let target = type_check_expr(&assign.target, bc, false);
            let value = type_check_expr(&assign.value, bc, false);
            let res = bc.fs.vals.unify_var_var(value, target);
            handle_result(res, &mut bc.fs, &assign.value.span, &assign.target.span);
        }
        StatementBody::ForLoop(for_loop) => {
            let mut inner_bc = bc.reborrow();
            // TODO: need to constrain the loop variable to the iterator's type
            let var_ty = if let Some(type_sig) = &for_loop.typ {
                inner_bc
                    .fs
                    .as_scope()
                    .parse_type_sig(type_sig, false, false)
            } else {
                inner_bc.fs.vals.context.top()
            };
            let type_key = inner_bc.fs.vals.new_key(var_ty);
            let slot = inner_bc
                .fs
                .locals
                .push((type_key, for_loop.var.clone(), None));
            assert!(for_loop.var_key.replace(Some(slot)).is_none());
            inner_bc
                .as_scope()
                .new_value(&for_loop.var, type_key, PreVariableRef::Local(slot));
            type_check_expr(&for_loop.range, &mut inner_bc, false);
            visit_block(&mut inner_bc, &for_loop.body);
        }
        StatementBody::WhileLoop(while_loop) => {
            let cond = type_check_expr(&while_loop.cond, bc, false);
            let bool_ty = bc.fs.vals.context.scalar(Scalar::Boolean);
            let res = bc.fs.vals.unify_var_value(cond, bool_ty);
            handle_result(res, &mut bc.fs, &while_loop.cond.span, &while_loop.key_span);
            visit_block(&mut bc.reborrow(), &while_loop.body);
        }
        StatementBody::IfStmt(if_stmt) => {
            let cond = type_check_expr(&if_stmt.cond, bc, false);
            let bool_ty = bc.fs.vals.context.scalar(Scalar::Boolean);
            let res = bc.fs.vals.unify_var_value(cond, bool_ty);
            handle_result(res, &mut bc.fs, &if_stmt.cond.span, &if_stmt.key_span);
            visit_block(&mut bc.reborrow(), &if_stmt.body);
            visit_block(&mut bc.reborrow(), &if_stmt.else_body);
        }
        StatementBody::Ret { key_span, val } => {
            let expr_ty_key = type_check_expr(val, bc, false);
            bc.fs.ret_merge.inputs.push((expr_ty_key, key_span.clone()));

            let ret_sk = bc.fs.vals.probe_value_ref(bc.fs.ret_merge.output).scalar;
            let ret_ty = Type {
                scalar: ret_sk,
                dims: None,
            };
            let ret_tk = bc.fs.vals.new_key(ret_ty);
            let res = bc.fs.vals.unify_var_var(ret_tk, expr_ty_key);
            handle_result(res, &mut bc.fs, &val.span, key_span);
        }
        StatementBody::Empty => {}
    }
}

fn type_check_expr<'a, 'm, 'f>(
    expr: &'a Expression,
    bs: &mut BlockScope<'a, 'm, 'f>,
    l_value: bool,
) -> TypeKey
where
    'a: 'm,
    'm: 'f,
{
    let key = match &expr.body {
        ExpressionBody::Literal(Literal::Int(_)) => bs
            .fs
            .as_scope()
            .resolved_key(&ResolvedType::scalar(Scalar::Integral)),
        ExpressionBody::Literal(Literal::Float(_)) => bs
            .fs
            .as_scope()
            .resolved_key(&ResolvedType::scalar(Scalar::Rational)),
        ExpressionBody::Literal(Literal::String(s)) => {
            bs.fs.as_scope().resolved_key(&ResolvedType {
                scalar: Scalar::Integral,
                dims: Some(vec![Dim::Constant(s.len().try_into().unwrap())]),
            })
        }
        ExpressionBody::Literal(Literal::Boolean(_)) => bs
            .fs
            .as_scope()
            .resolved_key(&ResolvedType::scalar(Scalar::Boolean)),
        ExpressionBody::Literal(Literal::Array(elems)) => {
            let elem_ty = bs.fs.vals.context.top();
            let elem_tk = bs.fs.vals.new_key(elem_ty);
            for elem in elems {
                let this_elem_tk = type_check_expr(elem, bs, l_value);
                let res = bs.fs.vals.unify_var_var(elem_tk, this_elem_tk);
                handle_result(res, &mut bs.fs, &elem.span, &expr.span);
            }
            let elem_ty = bs.fs.vals.probe_value_ref(elem_tk);
            let elem_sk = elem_ty.scalar;
            let array_ty = Type {
                scalar: elem_sk,
                dims: None,
            };
            let array_tk = bs.fs.vals.new_key(array_ty);
            let elem_span = elems
                .first()
                .map(|elem| elem.span.clone())
                .unwrap_or(expr.span.clone());
            bs.fs.add_constraint(Constraint::ArrayOf {
                elem_ty: elem_tk,
                elem_span,
                array_ty: array_tk,
                array_span: expr.span.clone(),
                len: elems.len(),
            });

            array_tk
        }
        ExpressionBody::Indexed(Indexed { array, indicies }) => {
            let array_tk = type_check_expr(array, bs, l_value);
            let array_sk = bs.fs.vals.probe_value_ref(array_tk).scalar;
            let ret_ty = bs.fs.vals.context.top();
            bs.fs
                .vals
                .context
                .scalar
                .unify_var_var(array_sk, ret_ty.scalar)
                .expect("ret_ty is fresh");
            let ret_tk = bs.fs.vals.new_key(ret_ty);
            let index_spans = indicies.iter().map(|index| index.span.clone());
            bs.fs.add_constraint(Constraint::IndexFrom {
                array_ty: array_tk,
                array_span: array.span.clone(),
                ret_ty: ret_tk,
                ret_span: expr.span.clone(),
                index: indicies.iter().map(From::from).zip(index_spans).collect(),
            });

            let mut index_exprs = Vec::new();

            for index in indicies {
                match &index.kind {
                    IndexKind::Single(expr) => {
                        index_exprs.push(expr);
                    }
                    IndexKind::Sliced(start, end) => {
                        index_exprs.extend(start);
                        index_exprs.extend(end);
                    }
                    IndexKind::Broadcast => {}
                }
            }

            for index_expr in index_exprs {
                let tk = type_check_expr(index_expr, bs, false);
                let integral_ty = bs.fs.vals.context.scalar(Scalar::Integral);
                let res = bs.fs.vals.unify_var_value(tk, integral_ty);
                handle_result(res, &mut bs.fs, &index_expr.span, &expr.span);
            }

            ret_tk
        }
        ExpressionBody::Ident(ident_ref) => {
            match bs.as_scope().vals_vis.get(ident_ref.ident.name.as_str()) {
                Some(&(variable_ref, type_key)) => {
                    assert!(ident_ref.var_key.replace(Some(variable_ref)).is_none());
                    // If we are being assigned to, need a fresh key and an entry in
                    // the merge constraint. Otherwise, just return the output key
                    if l_value {
                        match variable_ref {
                            PreVariableRef::Local(lvk) => {
                                if let (_, _, Some(merge)) = &mut bs.fs.locals[lvk] {
                                    let scalar = bs.fs.vals.probe_value_ref(merge.output).scalar;
                                    let ty = Type { scalar, dims: None };
                                    let tk = bs.fs.vals.new_key(ty);
                                    merge.inputs.push((tk, ident_ref.ident.span.clone()));
                                    tk
                                } else {
                                    todo!("Cannot mutate val");
                                }
                            }
                            // TODO: assert global is mutable
                            PreVariableRef::Global(_) => type_key,
                            PreVariableRef::Dim(_) => todo!("Cannot mutate dims"),
                        }
                    } else {
                        type_key
                    }
                }
                None => {
                    bs.fs
                        .errors
                        .push(TypingError::UnknownIdent(ident_ref.ident.clone()));
                    let ty = bs.fs.vals.context.top();
                    bs.fs.vals.new_key(ty)
                }
            }
        }
        ExpressionBody::Call(Call { func, args, key }) => {
            let (args_ty, args_span) = args
                .iter()
                .map(|arg| (type_check_expr(arg, bs, false), arg.span.clone()))
                .unzip();
            let ret_ty = bs.fs.vals.context.top();
            let ret_tk = bs.fs.vals.new_key(ret_ty);
            let call_key = bs.fs.calls.push(None);
            assert!(key.replace(Some(call_key)).is_none());

            bs.fs.add_constraint(Constraint::Call(
                CallConstraint {
                    func,
                    ret_span: expr.span.clone(),
                    args_ty,
                    args_span,
                    ret_ty: ret_tk,
                },
                call_key,
            ));

            ret_tk
        }
        ExpressionBody::Range(start, end) => {
            let start_ty = type_check_expr(start, bs, false);
            // TODO: this gets build repeatedly? Leak?
            let range_comp_ty = bs.fs.vals.context.scalar(Scalar::Integral);
            let range_comp_tk = bs.fs.vals.new_key(range_comp_ty);
            let res = bs.fs.vals.unify_var_var(start_ty, range_comp_tk);
            handle_result(res, &mut bs.fs, &start.span, &expr.span);
            let end_ty = type_check_expr(end, bs, false);
            let res = bs.fs.vals.unify_var_var(end_ty, range_comp_tk);
            handle_result(res, &mut bs.fs, &end.span, &expr.span);
            let dim_var = bs.fs.dims.push(None);
            let range_ty = bs.fs.vals.context.range(Dim::Variable(dim_var));
            bs.fs.vals.new_key(range_ty)
        }
    };

    assert!(expr.typ.replace(Some(key)).is_none());

    key
}
