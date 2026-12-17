use index_vec::IndexVec;
use itertools::Itertools;

use crate::{
    Dim, PreVariableRef, ResolvedType, Scalar, TypingError, VariableRef,
    error::Span,
    indices::LocalVarKey,
    parser::ast::{self, Ident},
    typing::{
        constraints::CallConstraint,
        contract::{ChildContractMap, Contract},
        format::TypeKeyRenderer,
        functions::{CallKind, FuncType, ModuleFnKind},
        scope::{FuncScope, TypeScope},
        tst::{self, Child, ProgramFnCall},
    },
};

const VISITOR_SETS: &str = "The AST visitor, visit_function, sets this cell";

fn new_local(typed: &mut tst::FuncDef) -> LocalVarKey {
    typed.locals.push(ResolvedType::top())
}

fn validate_type(ty: ResolvedType, span: Span, errors: &mut Vec<TypingError>) -> ResolvedType {
    let invalid = match &ty {
        ResolvedType {
            scalar: Scalar::Top,
            ..
        } => true,
        ResolvedType { dims: None, .. } => true,
        ResolvedType {
            dims: Some(dims), ..
        } => dims.iter().any(|d| matches!(d, Dim::Top)),
    };
    if invalid {
        errors.push(TypingError::AmbiguousType(ty.clone(), span));
    }
    ty
}

pub fn typify_function<'ast>(
    func: &ast::FuncDef,
    func_type: &FuncType<&'ast Ident>,
    fs: &mut FuncScope,
) -> tst::FuncDef {
    let args = func
        .args
        .iter()
        .zip_eq(func_type.args.iter())
        .map(|((name, _), (_, typ))| (name.clone(), typ.clone()))
        .collect::<Vec<_>>();

    let named_dims = func_type.named_dims.iter().map(|&id| id.clone()).collect();

    // TODO: don't clone here when resolve and friends can be called on just `vals`
    let locals = fs
        .locals
        .clone()
        .into_iter()
        .map(|(tk, ident, _merge)| {
            validate_type(
                fs.as_scope().vals.render_key(tk),
                ident.span,
                &mut fs.errors,
            )
        })
        .collect();

    let mut result = tst::FuncDef {
        name: func.name.name.clone(),
        is_pure: func.is_pure,
        generics: func.generics.clone(),
        named_dims,
        args,
        ret_type: func_type.ret.clone(),
        body: Vec::new(),
        contracts: IndexVec::new(),
        children_contract_map: ChildContractMap::default(),
        callees: IndexVec::new(),
        locals,
        errors: std::mem::take(&mut fs.errors),
    };

    result.body = func
        .body
        .iter()
        .map(|stmt| typify_statement(stmt, fs, &mut result))
        .collect();

    result
}

fn typify_statement(
    stmt: &ast::Statement,
    fs: &mut FuncScope,
    typed: &mut tst::FuncDef,
) -> tst::Statement {
    // println!("statement: {:?}", stmt);
    match &stmt.body {
        ast::StatementBody::Void(expression) => {
            tst::Statement::Void(Box::new(typify_expression(expression, fs, typed)))
        }
        ast::StatementBody::VarDef(var_def) => tst::Statement::VarDef(tst::VarDef {
            is_val: var_def.is_val,
            value: Box::new(typify_expression(&var_def.value, fs, typed)),
            // If this is unset, the variable is undeclared
            slot: var_def.var_key.get().unwrap_or_else(|| new_local(typed)),
        }),
        ast::StatementBody::Assign(assign) => {
            let target = Box::new(typify_expression(&assign.target, fs, typed));
            let value = Box::new(typify_expression(&assign.value, fs, typed));
            tst::Statement::Assign(tst::Assign {
                target,
                value,
                typ: assign.typ,
            })
        }
        ast::StatementBody::ForLoop(for_loop) => {
            let key_span = for_loop.key_span.clone();
            let var = for_loop.var_key.get().unwrap_or_else(|| new_local(typed));
            let range = Box::new(typify_expression(&for_loop.range, fs, typed));
            let body = for_loop
                .body
                .iter()
                .map(|stmt| typify_statement(stmt, fs, typed))
                .collect();
            tst::Statement::ForLoop(tst::ForLoop {
                key_span,
                var,
                range,
                body,
            })
        }
        ast::StatementBody::WhileLoop(while_loop) => {
            let key_span = while_loop.key_span.clone();
            let cond = Box::new(typify_expression(&while_loop.cond, fs, typed));
            let body = while_loop
                .body
                .iter()
                .map(|stmt| typify_statement(stmt, fs, typed))
                .collect();
            tst::Statement::WhileLoop(tst::WhileLoop {
                key_span,
                cond,
                body,
            })
        }
        ast::StatementBody::IfStmt(if_stmt) => {
            let key_span = if_stmt.key_span.clone();
            let cond = Box::new(typify_expression(&if_stmt.cond, fs, typed));
            let body = if_stmt
                .body
                .iter()
                .map(|stmt| typify_statement(stmt, fs, typed))
                .collect();
            let else_body = if_stmt
                .else_body
                .iter()
                .map(|stmt| typify_statement(stmt, fs, typed))
                .collect();
            tst::Statement::IfStmt(tst::IfStmt {
                key_span,
                cond,
                body,
                else_body,
            })
        }
        ast::StatementBody::Ret { key_span, val } => tst::Statement::Ret {
            key_span: key_span.clone(),
            val: Box::new(typify_expression(val, fs, typed)),
        },
        ast::StatementBody::Empty => tst::Statement::Empty,
    }
}

fn typify_expression(
    expr: &ast::Expression,
    fs: &mut FuncScope,
    typed: &mut tst::FuncDef,
) -> tst::Expression {
    let body = match &expr.body {
        ast::ExpressionBody::Literal(literal) => {
            tst::ExpressionBody::Literal(typify_literal(literal, fs, typed))
        }
        ast::ExpressionBody::Indexed(indexed) => {
            tst::ExpressionBody::Indexed(typify_indexed(indexed, fs, typed))
        }
        ast::ExpressionBody::Ident(ident_ref) => {
            let vr = match ident_ref.var_key.get() {
                // TODO: validate that dim isn't Top here?
                Some(PreVariableRef::Dim(dk)) => {
                    VariableRef::Dim(fs.vals.context.dim.probe_value(dk).into())
                }
                Some(PreVariableRef::Local(lvk)) => VariableRef::Local(lvk),
                Some(PreVariableRef::Global(gvk)) => VariableRef::Global(gvk),
                // This only happens if there isn't a defined variable that matches
                // this ident, so there is already an error and we just recover
                // gracefully
                None => VariableRef::Local(new_local(typed)),
            };
            tst::ExpressionBody::Ident(vr)
        }
        ast::ExpressionBody::Call(call) => {
            let call_key = call.key.get().expect(VISITOR_SETS);
            let (child, dims) = if let Some(call_kind) = &fs.calls[call_key] {
                match call_kind {
                    CallKind::Contract(constraint) => {
                        // TODO: can remove this clone if I rework resolve/render_key to borrow just `vals`
                        // rather than all of `fs`
                        let CallConstraint {
                            func,
                            ret_span: _,
                            args_ty,
                            args_span: _,
                            ret_ty,
                        } = constraint.clone();
                        let args = args_ty
                            .iter()
                            .zip_eq(call.args.iter())
                            .map(|(&k, arg_expr)| {
                                validate_type(
                                    fs.as_scope().vals.render_key(k),
                                    arg_expr.span.clone(),
                                    &mut typed.errors,
                                )
                            })
                            .collect::<Vec<_>>();
                        let ret = validate_type(
                            fs.as_scope().vals.render_key(ret_ty),
                            expr.span.clone(),
                            &mut typed.errors,
                        );
                        let contract = Contract {
                            name: func.name.clone(),
                            args,
                            ret,
                            call_site: expr.span.clone(),
                        };
                        (
                            Some(Child::Contract(typed.contracts.push(contract))),
                            IndexVec::new(),
                        )
                    }
                    CallKind::ModuleFn {
                        key,
                        generics,
                        dims,
                        vec_dims,
                    } => {
                        let mfk = &fs.ms.functions[*key].0;
                        match mfk {
                            ModuleFnKind::Builtin(builtin) => {
                                (Some(Child::Builtin(*builtin, *vec_dims)), IndexVec::new())
                            }
                            ModuleFnKind::ProgramFn(prog_func_key) => {
                                let generics = generics
                                    .iter()
                                    .map(|k| fs.vals.context.scalar.probe_value(*k))
                                    .collect();
                                let dims = dims
                                    .iter()
                                    .map(|k| fs.vals.context.dim.probe_value(*k).into())
                                    .collect();
                                (
                                    Some(Child::Program(
                                        typed.callees.push((
                                            ProgramFnCall {
                                                key: *prog_func_key,
                                                generics,
                                            },
                                            expr.span.clone(),
                                        )),
                                        *vec_dims,
                                    )),
                                    dims,
                                )
                            }
                        }
                    }
                }
            } else {
                (None, IndexVec::new())
            };
            let args = call
                .args
                .iter()
                .map(|arg| typify_expression(arg, fs, typed))
                .collect();
            // TODO this should be an index vec
            tst::ExpressionBody::Call(tst::Call {
                func: child,
                args,
                dims,
            })
        }
        ast::ExpressionBody::Range(start, end) => {
            let start = Box::new(typify_expression(start, fs, typed));
            let end = Box::new(typify_expression(end, fs, typed));
            tst::ExpressionBody::Range(start, end)
        }
    };

    let span = expr.span.clone();
    // println!("expression: {:#?}", expr);
    let tk = expr.typ.get().expect(VISITOR_SETS);
    // println!(
    //     "expression typ key: {:?}",
    //     fs.as_scope().vals.render_key(tk)
    // );
    let typ = validate_type(
        fs.as_scope().vals.render_key(tk),
        expr.span.clone(),
        &mut typed.errors,
    );

    tst::Expression { span, body, typ }
}

fn typify_literal(
    literal: &ast::Literal,
    fs: &mut FuncScope,
    typed: &mut tst::FuncDef,
) -> tst::Literal {
    match literal {
        ast::Literal::Int(i) => tst::Literal::Int(*i),
        ast::Literal::Float(f) => tst::Literal::Float(*f),
        ast::Literal::Boolean(b) => tst::Literal::Boolean(*b),
        ast::Literal::String(s) => tst::Literal::String(s.clone()),
        ast::Literal::Array(expressions) => tst::Literal::Array(
            expressions
                .iter()
                .map(|e| typify_expression(e, fs, typed))
                .collect(),
        ),
    }
}

fn typify_indexed(
    indexed: &ast::Indexed,
    fs: &mut FuncScope,
    typed: &mut tst::FuncDef,
) -> tst::Indexed {
    let array = Box::new(typify_expression(&indexed.array, fs, typed));
    let indicies = indexed
        .indicies
        .iter()
        .map(|index| match &index.kind {
            ast::IndexKind::Single(expression) => {
                tst::Index::Single(Box::new(typify_expression(expression, fs, typed)))
            }
            ast::IndexKind::Sliced(start, end) => {
                let start = start
                    .as_ref()
                    .map(|e| Box::new(typify_expression(e, fs, typed)));
                let end = end
                    .as_ref()
                    .map(|e| Box::new(typify_expression(e, fs, typed)));

                tst::Index::Sliced(start, end)
            }
            ast::IndexKind::Broadcast => tst::Index::Broadcast,
        })
        .collect();
    tst::Indexed { array, indicies }
}
