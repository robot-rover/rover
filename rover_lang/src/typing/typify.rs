use index_vec::IndexVec;

use crate::{
    parser::ast::{self, Ident},
    typing::{
        constraints::CallConstraint,
        contract::{ChildContractMap, Contract},
        functions::{CallKind, FuncType, ModuleFnKind},
        scope::{FuncScope, TypeScope},
        tst::{self, Child, ProgramFnCall},
    },
};

pub fn typify_function<'ast>(
    func: &ast::FuncDef,
    func_type: &FuncType<&'ast str>,
    fs: &mut FuncScope,
) -> tst::FuncDef {
    let args = func
        .args
        .iter()
        .zip(func_type.args.iter())
        .map(|((name, _), (_, typ))| (name.clone(), typ.clone()))
        .collect::<Vec<_>>();

    let named_dims = func_type
        .named_dims
        .iter()
        .map(|s| Ident {
            name: s.to_string(),
        })
        .collect();

    // TODO: don't clone here when resolve and friends can be called on just `vals`
    let locals = fs
        .locals
        .clone()
        .into_iter()
        .map(|tk| fs.as_scope().resolve_key(tk))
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
    println!("statement: {:?}", stmt);
    match stmt {
        ast::Statement::Void(expression) => {
            tst::Statement::Void(Box::new(typify_expression(expression, fs, typed)))
        }
        ast::Statement::VarDef(var_def) => tst::Statement::VarDef(tst::VarDef {
            is_val: var_def.is_val,
            value: Box::new(typify_expression(&var_def.value, fs, typed)),
            slot: var_def.var_key.get().unwrap(),
        }),
        ast::Statement::Assign(assign) => {
            let target = Box::new(typify_expression(&assign.target, fs, typed));
            let value = Box::new(typify_expression(&assign.value, fs, typed));
            tst::Statement::Assign(tst::Assign {
                target,
                value,
                typ: assign.typ,
            })
        }
        ast::Statement::ForLoop(for_loop) => {
            let var = for_loop.var_key.get().unwrap();
            let range = Box::new(typify_expression(&for_loop.range, fs, typed));
            let body = for_loop
                .body
                .iter()
                .map(|stmt| typify_statement(stmt, fs, typed))
                .collect();
            tst::Statement::ForLoop(tst::ForLoop { var, range, body })
        }
        ast::Statement::WhileLoop(while_loop) => {
            let cond = Box::new(typify_expression(&while_loop.cond, fs, typed));
            let body = while_loop
                .body
                .iter()
                .map(|stmt| typify_statement(stmt, fs, typed))
                .collect();
            tst::Statement::WhileLoop(tst::WhileLoop { cond, body })
        }
        ast::Statement::IfStmt(if_stmt) => {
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
                cond,
                body,
                else_body,
            })
        }
        ast::Statement::Ret(expression) => {
            tst::Statement::Ret(Box::new(typify_expression(expression, fs, typed)))
        }
        ast::Statement::Empty => tst::Statement::Empty,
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
            tst::ExpressionBody::Ident(ident_ref.var_key.get().unwrap())
        }
        ast::ExpressionBody::Call(call) => {
            let call_key = call.key.get().unwrap();
            let call_kind = fs.calls.get(call_key).unwrap().as_ref().unwrap();
            let child = match call_kind {
                CallKind::Contract(constraint) => {
                    // TODO: can remove this clone if I rework resolve/resolve_key to borrow just `vals`
                    // rather than all of `fs`
                    let CallConstraint {
                        func,
                        args_ty,
                        ret_ty,
                    } = constraint.clone();
                    let args = args_ty
                        .iter()
                        .map(|&k| fs.as_scope().resolve_key(k))
                        .collect::<Vec<_>>();
                    let ret = fs.as_scope().resolve_key(ret_ty);
                    let contract = Contract {
                        name: func.to_string(),
                        args,
                        ret,
                    };
                    Child::Contract(typed.contracts.push(contract))
                }
                CallKind::ModuleFn {
                    key,
                    generics,
                    dims,
                    vec_dims,
                } => {
                    let mfk = &fs.ms.functions[*key].0;
                    match mfk {
                        ModuleFnKind::Builtin(builtin) => Child::Builtin(*builtin, *vec_dims),
                        ModuleFnKind::ProgramFn(prog_func_key) => {
                            let generics = generics
                                .iter()
                                .map(|k| fs.vals.context.scalar.probe_value(*k))
                                .collect();
                            let dims = dims
                                .iter()
                                .map(|k| fs.vals.context.dim.probe_value(*k))
                                .collect();
                            Child::Program(
                                typed.callees.push(ProgramFnCall {
                                    key: *prog_func_key,
                                    generics,
                                    dims,
                                }),
                                *vec_dims,
                            )
                        }
                    }
                }
            };
            let args = call
                .args
                .iter()
                .map(|arg| typify_expression(arg, fs, typed))
                .collect();
            // TODO this should be an index vec
            tst::ExpressionBody::Call(tst::Call { func: child, args })
        }
        ast::ExpressionBody::Range(start, end) => {
            let start = Box::new(typify_expression(start, fs, typed));
            let end = Box::new(typify_expression(end, fs, typed));
            tst::ExpressionBody::Range(start, end)
        }
    };

    println!("expression: {:#?}", expr);
    let tk = expr.typ.get().unwrap();
    println!("expression typ key: {:?}", fs.as_scope().render_key(tk));
    let typ = fs.as_scope().resolve_key(tk);

    tst::Expression { body, typ }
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
        .map(|index| match index {
            ast::Index::Single(expression) => {
                tst::Index::Single(Box::new(typify_expression(expression, fs, typed)))
            }
            ast::Index::Sliced(start, end) => {
                let start = start
                    .as_ref()
                    .map(|e| Box::new(typify_expression(e, fs, typed)));
                let end = end
                    .as_ref()
                    .map(|e| Box::new(typify_expression(e, fs, typed)));

                tst::Index::Sliced(start, end)
            }
            ast::Index::Broadcast => tst::Index::Broadcast,
        })
        .collect();
    tst::Indexed { array, indicies }
}
