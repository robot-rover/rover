
use crate::parser::ast::*;

use super::{
    check::{BlockScope, Constraint, FuncScope, ModScope},
    types::{Builtins, Dim, Scalar, Type, TypeKey, parse_func_type},
};

pub fn type_check_mod<'ast>(module: &'ast Program) {
    let builtins = Builtins::new();
    let default_vis = builtins.get_types();

    let mut functions = builtins.get_funcs();
    functions.extend(
        module
            .functions
            .iter()
            .map(|f| (&f.name, parse_func_type(f, &default_vis))),
    );

    let mut file = ModScope { functions };

    for function in &module.functions {
        type_check_func(function, &mut file);
    }
}

pub fn type_check_func<'ast>(function: &'ast FuncDef, file: &mut ModScope<'ast>) {
    let mut fs = FuncScope::new(file);
    let mut bs = BlockScope::new(&mut fs);

    for (name, typ) in &function.args {
        bs.new_ident(name, false, Some(typ));
    }

    for (idx, dim) in function.generics.iter().enumerate() {
        bs.fs.fds.new_named_dim(dim, idx);
    }

    type_check_block(&function.body, bs);
}

fn type_check_block<'a, 'm, 'f>(block: &'a Vec<Statement>, mut bs: BlockScope<'a, 'm, 'f>) {
    for stmt in block {
        type_check_stmt(stmt, &mut bs);
    }
}

fn type_check_stmt<'a, 'm, 'f>(stmt: &'a Statement, bs: &mut BlockScope<'a, 'm, 'f>) {
    match stmt {
        Statement::VarDef(var_def) => {
            bs.new_ident(&var_def.name, false, var_def.typ.as_ref());

            type_check_expr(&var_def.value, bs);
        }
        Statement::Void(expression) => {
            type_check_expr(expression, bs);
        }
        Statement::Assign(assign) => {
            // TODO: ensure this is an lvalue
            type_check_expr(&assign.target, bs);
            type_check_expr(&assign.value, bs);
        }
        Statement::ForLoop(for_loop) => {
            type_check_expr(&for_loop.range, bs);

            let mut inner_bc = bs.reborrow();
            inner_bc.new_ident(&for_loop.var, false, None);

            type_check_block(&for_loop.body, inner_bc);
        }
        Statement::WhileLoop(while_loop) => {
            type_check_expr(&while_loop.cond, bs);
            type_check_block(&while_loop.body, bs.reborrow());
        }
        Statement::IfStmt(if_stmt) => {
            type_check_expr(&if_stmt.cond, bs);
            type_check_block(&if_stmt.body, bs.reborrow());
        }
        Statement::Ret(expression) => {
            type_check_expr(expression, bs);
        }
        Statement::Empty => {}
    }
}

fn type_check_expr<'a, 'm, 'f>(expr: &'a Expression, bs: &mut BlockScope<'a, 'm, 'f>) -> TypeKey {
    match expr {
        Expression::Literal(Literal::Int(_)) => bs.fs.fds.new_type(Scalar::Integral.into()),
        Expression::Literal(Literal::Float(_)) => bs.fs.fds.new_type(Scalar::Rational.into()),
        Expression::Literal(Literal::String(_)) => bs.fs.fds.new_type(Scalar::String.into()),
        Expression::Literal(Literal::Array(elems)) => {
            let elem_ty = bs.fs.fds.new_type(Type::Top);
            for elem in elems {
                let this_elem_ty = type_check_expr(elem, bs);
                bs.fs
                    .fds
                    .types
                    .unify_var_var(elem_ty, this_elem_ty)
                    .unwrap();
            }
            let outer_dim = bs.fs.fds.new_dim(Dim::Constant(elems.len()));
            let other_dim = bs.fs.fds.new_dim(Dim::ManyTop);
            let array_ty = bs.fs.fds.new_type(Type::Array {
                scalar: elem_ty,
                dims: vec![outer_dim, other_dim],
            });
            bs.fs.add_constraint(Constraint::ArrayOf {
                elem_ty,
                array_ty,
                outer_dim,
            });

            array_ty
        }
        Expression::Indexed(Indexed { array, indicies }) => {
            let array_ty = type_check_expr(array, bs);
            let ret_ty = bs.fs.fds.new_type(Type::Top);
            bs.fs.add_constraint(Constraint::IndexFrom {
                array_ty,
                ret_ty,
                index: indicies.iter().map(From::from).collect(),
            });

            ret_ty
        }
        Expression::Ident(ident) => bs.resolve_ident(ident),
        Expression::Call(Call { func, args }) => {
            let func = bs.fs.ms.functions.get(func).unwrap();

            let args_ty = args
                .iter()
                .map(|arg| type_check_expr(arg, bs))
                .collect::<Vec<_>>();
            let ret_ty = bs.fs.fds.new_type(Type::Top);

            bs.fs.add_constraint(Constraint::Call {
                func,
                args_ty,
                ret_ty,
            });

            ret_ty
        }
        Expression::Range(start, end) => {
            let idx_ty = bs.fs.fds.new_type(Scalar::Integral.into());
            bs.fs
                .fds
                .types
                .unify_var_value(idx_ty, Scalar::Integral.into())
                .unwrap();
            bs.fs
                .fds
                .types
                .unify_var_value(idx_ty, Scalar::Integral.into())
                .unwrap();

            let elem_ty = bs.fs.fds.new_type(Scalar::Integral.into());

            let dkey = bs.fs.fds.new_dim(Dim::Top);
            bs.fs.fds.new_type(Type::Array {
                scalar: idx_ty,
                dims: vec![dkey],
            })
        }
    }
}
