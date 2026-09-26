use std::mem;

use index_vec::IndexVec;

use crate::{
    parser::ast::{self, Ident}, typing::{
        contract::{ChildContractMap, Contract}, functions::{CallKind, FuncType, ModuleFnKind}, scope::{FuncScope, TypeScope}, tst::{self, ChildFnKey, ChildKind, ProgramFnCall},
    },
};

type Calls = IndexVec<ChildFnKey, ChildKind>;

pub fn typify_function<'ast>(
    func: &ast::FuncDef,
    func_type: &FuncType<&'ast str>,
    fs: &mut FuncScope,
) -> tst::FuncDef {
    let mut children = Calls::new();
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

    let contracts = mem::take(&mut fs.contracts)
        .clone()
        .iter()
        .map(|cc| {
            let args = cc
                .args_ty
                .iter()
                .map(|&k| fs.as_scope().resolve_key(k))
                .collect::<Vec<_>>();
            let ret = fs.as_scope().resolve_key(cc.ret_ty);
            Contract {
                name: cc.func.to_string(),
                args,
                ret,
            }
        })
        .collect();

    let body = func
        .body
        .iter()
        .map(|stmt| typify_statement(stmt, fs, &mut children))
        .collect();

    tst::FuncDef {
        is_pure: func.is_pure,
        generics: func.generics.clone(),
        named_dims,
        args,
        ret_type: func_type.ret.clone(),
        body,
        contracts,
        children,
        children_contract_map: ChildContractMap::default(),
    }
}

fn typify_statement(
    stmt: &ast::Statement,
    fs: &mut FuncScope,
    all_calls: &mut Calls,
) -> tst::Statement {
    println!("statement: {:?}", stmt);
    match stmt {
        ast::Statement::Void(expression) => {
            tst::Statement::Void(Box::new(typify_expression(expression, fs, all_calls)))
        }
        ast::Statement::VarDef(var_def) => tst::Statement::VarDef(tst::VarDef {
            is_val: var_def.is_val,
            value: Box::new(typify_expression(&var_def.value, fs, all_calls)),
            slot: var_def.var_key.get().unwrap(),
        }),
        ast::Statement::Assign(assign) => {
            let target = Box::new(typify_expression(&assign.target, fs, all_calls));
            let value = Box::new(typify_expression(&assign.value, fs, all_calls));
            tst::Statement::Assign(tst::Assign {
                target,
                value,
                typ: assign.typ,
            })
        }
        ast::Statement::ForLoop(for_loop) => {
            let var = for_loop.var_key.get().unwrap();
            let range = Box::new(typify_expression(&for_loop.range, fs, all_calls));
            let body = for_loop
                .body
                .iter()
                .map(|stmt| typify_statement(stmt, fs, all_calls))
                .collect();
            tst::Statement::ForLoop(tst::ForLoop { var, range, body })
        }
        ast::Statement::WhileLoop(while_loop) => {
            let cond = Box::new(typify_expression(&while_loop.cond, fs, all_calls));
            let body = while_loop
                .body
                .iter()
                .map(|stmt| typify_statement(stmt, fs, all_calls))
                .collect();
            tst::Statement::WhileLoop(tst::WhileLoop { cond, body })
        }
        ast::Statement::IfStmt(if_stmt) => {
            let cond = Box::new(typify_expression(&if_stmt.cond, fs, all_calls));
            let body = if_stmt
                .body
                .iter()
                .map(|stmt| typify_statement(stmt, fs, all_calls))
                .collect();
            let else_body = if_stmt
                .else_body
                .iter()
                .map(|stmt| typify_statement(stmt, fs, all_calls))
                .collect();
            tst::Statement::IfStmt(tst::IfStmt {
                cond,
                body,
                else_body,
            })
        }
        ast::Statement::Ret(expression) => {
            tst::Statement::Ret(Box::new(typify_expression(expression, fs, all_calls)))
        }
        ast::Statement::Empty => tst::Statement::Empty,
    }
}

fn typify_expression(
    expr: &ast::Expression,
    fs: &mut FuncScope,
    all_calls: &mut Calls,
) -> tst::Expression {
    let body = match &expr.body {
        ast::ExpressionBody::Literal(literal) => {
            tst::ExpressionBody::Literal(typify_literal(literal, fs, all_calls))
        }
        ast::ExpressionBody::Indexed(indexed) => {
            tst::ExpressionBody::Indexed(typify_indexed(indexed, fs, all_calls))
        }
        ast::ExpressionBody::Ident(ident_ref) => {
            tst::ExpressionBody::Ident(ident_ref.var_key.get().unwrap())
        }
        ast::ExpressionBody::Call(call) => {
            let call_key = call.key.get().unwrap();
            let call_kind = fs.calls.get(call_key).unwrap().as_ref().unwrap();
            let func = match call_kind {
                CallKind::Contract(contract_key) => ChildKind::Contract(*contract_key),
                CallKind::ModuleFn {
                    key,
                    generics,
                    dims,
                } => {
                    let mfk = &fs.ms.functions[*key].0;
                    match mfk {
                        ModuleFnKind::Builtin(builtin) => ChildKind::Builtin(*builtin),
                        ModuleFnKind::ProgramFn(prog_func_key) => {
                            let generics = generics
                                .iter()
                                .map(|k| fs.vals.context.scalar.probe_value(*k))
                                .collect();
                            let dims = dims
                                .iter()
                                .map(|k| fs.vals.context.dim.probe_value(*k))
                                .collect();
                            ProgramFnCall {
                                key: *prog_func_key,
                                generics,
                                dims,
                                contracts: Vec::new(),
                            }
                        }
                    }
                }
            };
            let args = call
                .args
                .iter()
                .map(|arg| typify_expression(arg, fs, all_calls))
                .collect();
            // TODO this should be an index vec
            let child_key = all_calls.push(func.clone());
            tst::ExpressionBody::Call(tst::Call { func: child_key, args })
        }
        ast::ExpressionBody::Range(start, end) => {
            let start = Box::new(typify_expression(start, fs, all_calls));
            let end = Box::new(typify_expression(end, fs, all_calls));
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
    all_calls: &mut Calls,
) -> tst::Literal {
    match literal {
        ast::Literal::Int(i) => tst::Literal::Int(*i),
        ast::Literal::Float(f) => tst::Literal::Float(*f),
        ast::Literal::Boolean(b) => tst::Literal::Boolean(*b),
        ast::Literal::String(s) => tst::Literal::String(s.clone()),
        ast::Literal::Array(expressions) => tst::Literal::Array(
            expressions
                .iter()
                .map(|e| typify_expression(e, fs, all_calls))
                .collect(),
        ),
    }
}

fn typify_indexed(
    indexed: &ast::Indexed,
    fs: &mut FuncScope,
    all_calls: &mut Calls,
) -> tst::Indexed {
    let array = Box::new(typify_expression(&indexed.array, fs, all_calls));
    let indicies = indexed
        .indicies
        .iter()
        .map(|index| match index {
            ast::Index::Single(expression) => {
                tst::Index::Single(Box::new(typify_expression(expression, fs, all_calls)))
            }
            ast::Index::Sliced(start, end) => {
                let start = start
                    .as_ref()
                    .map(|e| Box::new(typify_expression(e, fs, all_calls)));
                let end = end
                    .as_ref()
                    .map(|e| Box::new(typify_expression(e, fs, all_calls)));

                tst::Index::Sliced(start, end)
            }
            ast::Index::Broadcast => tst::Index::Broadcast,
        })
        .collect();
    tst::Indexed { array, indicies }
}
