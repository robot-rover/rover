use std::mem;

use crate::{
    parser::ast,
    typing::{
        contract::Contract,
        functions::FuncType,
        scope::{FuncScope, TypeScope},
        tst,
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

    let contracts = mem::take(&mut fs.contracts)
        .clone()
        .iter()
        .map(|cc| {
            let args = cc
                .args_ty
                .iter()
                .map(|&k| ((), fs.as_scope().resolve_key(k)))
                .collect::<Vec<_>>();
            let ret = fs.as_scope().resolve_key(cc.ret_ty);
            let ty = FuncType {
                args,
                generics: vec![],
                named_dims: vec![],
                ret,
            };
            Contract {
                name: cc.func.to_string(),
                ty,
            }
        })
        .collect();

    let body = func
        .body
        .iter()
        .map(|stmt| typify_statement(stmt, fs))
        .collect();

    tst::FuncDef {
        is_pure: func.is_pure,
        generics: func.generics.clone(),
        args,
        ret_type: func_type.ret.clone(),
        body,
        contracts,
    }
}

fn typify_statement(stmt: &ast::Statement, fs: &mut FuncScope) -> tst::Statement {
    println!("statement: {:?}", stmt);
    match stmt {
        ast::Statement::Void(expression) => {
            tst::Statement::Void(Box::new(typify_expression(expression, fs)))
        }
        ast::Statement::VarDef(var_def) => tst::Statement::VarDef(tst::VarDef {
            is_val: var_def.is_val,
            value: Box::new(typify_expression(&var_def.value, fs)),
            slot: var_def.var_key.get().unwrap(),
        }),
        ast::Statement::Assign(assign) => {
            let target = Box::new(typify_expression(&assign.target, fs));
            let value = Box::new(typify_expression(&assign.value, fs));
            tst::Statement::Assign(tst::Assign {
                target,
                value,
                typ: assign.typ,
            })
        }
        ast::Statement::ForLoop(for_loop) => {
            let var = for_loop.var_key.get().unwrap();
            let range = Box::new(typify_expression(&for_loop.range, fs));
            let body = for_loop
                .body
                .iter()
                .map(|stmt| typify_statement(stmt, fs))
                .collect();
            tst::Statement::ForLoop(tst::ForLoop { var, range, body })
        }
        ast::Statement::WhileLoop(while_loop) => {
            let cond = Box::new(typify_expression(&while_loop.cond, fs));
            let body = while_loop
                .body
                .iter()
                .map(|stmt| typify_statement(stmt, fs))
                .collect();
            tst::Statement::WhileLoop(tst::WhileLoop { cond, body })
        }
        ast::Statement::IfStmt(if_stmt) => {
            let cond = Box::new(typify_expression(&if_stmt.cond, fs));
            let body = if_stmt
                .body
                .iter()
                .map(|stmt| typify_statement(stmt, fs))
                .collect();
            let else_body = if_stmt
                .else_body
                .iter()
                .map(|stmt| typify_statement(stmt, fs))
                .collect();
            tst::Statement::IfStmt(tst::IfStmt {
                cond,
                body,
                else_body,
            })
        }
        ast::Statement::Ret(expression) => {
            tst::Statement::Ret(Box::new(typify_expression(expression, fs)))
        }
        ast::Statement::Empty => tst::Statement::Empty,
    }
}

fn typify_expression(expr: &ast::Expression, fs: &mut FuncScope) -> tst::Expression {
    let body = match &expr.body {
        ast::ExpressionBody::Literal(literal) => {
            tst::ExpressionBody::Literal(typify_literal(literal, fs))
        }
        ast::ExpressionBody::Indexed(indexed) => {
            tst::ExpressionBody::Indexed(typify_indexed(indexed, fs))
        }
        ast::ExpressionBody::Ident(ident_ref) => {
            tst::ExpressionBody::Ident(ident_ref.var_key.get().unwrap())
        }
        ast::ExpressionBody::Call(call) => {
            let call_key = call.key.get().unwrap();
            let call_kind = fs.calls.get(call_key).unwrap().unwrap();
            let args = call
                .args
                .iter()
                .map(|arg| typify_expression(arg, fs))
                .collect();
            tst::ExpressionBody::Call(tst::Call {
                func: call_kind,
                args,
            })
        }
        ast::ExpressionBody::Range(start, end) => {
            let start = Box::new(typify_expression(start, fs));
            let end = Box::new(typify_expression(end, fs));
            tst::ExpressionBody::Range(start, end)
        }
    };

    println!("expression: {:#?}", expr);
    let tk = expr.typ.get().unwrap();
    println!("expression typ key: {:?}", fs.as_scope().render_key(tk));
    let typ = fs.as_scope().resolve_key(tk);

    tst::Expression { body, typ }
}

fn typify_literal(literal: &ast::Literal, fs: &mut FuncScope) -> tst::Literal {
    match literal {
        ast::Literal::Int(i) => tst::Literal::Int(*i),
        ast::Literal::Float(f) => tst::Literal::Float(*f),
        ast::Literal::Boolean(b) => tst::Literal::Boolean(*b),
        ast::Literal::String(s) => tst::Literal::String(s.clone()),
        ast::Literal::Array(expressions) => tst::Literal::Array(
            expressions
                .iter()
                .map(|e| typify_expression(e, fs))
                .collect(),
        ),
    }
}

fn typify_indexed(indexed: &ast::Indexed, fs: &mut FuncScope) -> tst::Indexed {
    let array = Box::new(typify_expression(&indexed.array, fs));
    let indicies = indexed
        .indicies
        .iter()
        .map(|index| match index {
            ast::Index::Single(expression) => {
                tst::Index::Single(Box::new(typify_expression(expression, fs)))
            }
            ast::Index::Sliced(start, end) => {
                let start = start.as_ref().map(|e| Box::new(typify_expression(e, fs)));
                let end = end.as_ref().map(|e| Box::new(typify_expression(e, fs)));

                tst::Index::Sliced(start, end)
            }
            ast::Index::Broadcast => tst::Index::Broadcast,
        })
        .collect();
    tst::Indexed { array, indicies }
}
