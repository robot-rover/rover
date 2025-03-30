use hashbrown::HashMap;

use crate::parser::ast::*;

use super::{
    check::{BlockScope, Constraint, DimOrTypeKey, FuncScope, ModScope},
    types::{Builtins, Dim, FuncType, Scalar, Type, TypeKey, parse_func_type},
};

pub fn type_check_mod<'ast>(module: &'ast Program) {
    let default_vis = Builtins::get_types();

    let mut functions: HashMap<&'ast str, FuncType<'ast>> = HashMap::new();
    functions.extend(Builtins::get_funcs());
    functions.extend(
        module
            .functions
            .iter()
            .map(|f| (f.name.name.as_str(), parse_func_type(f, &default_vis))),
    );

    let mut file = ModScope { functions };

    for function in &module.functions {
        type_check_func(function, &mut file, &default_vis);
    }
}

pub fn type_check_func<'ast>(
    function: &'ast FuncDef,
    file: &mut ModScope<'ast>,
    default_vis: &HashMap<&'ast str, Scalar>,
) {
    println!("Typechecking {:?}", function.name);
    let mut fs = FuncScope::new(file);

    // TODO: Probably better to create a reborrowable type that combines
    // unification table with a hashmap (utilizing im and unification table snapshots)
    for (name, typ) in default_vis {
        fs.fds.new_named_type(name, Type::scalar(*typ));
    }

    let mut bs = BlockScope::new(&mut fs);

    for (_, ident) in function.generics.iter().enumerate() {
        bs.fs.fds.new_named_type(ident.name.as_str(), Type::top());
    }

    for (name, typ) in &function.args {
        bs.new_ident(name, false, Some(typ));
    }

    for (name, dim) in bs.fs.fds.get_named_dims() {
        bs.new_dim_ident(name, dim);
    }

    type_check_block(&function.body, bs);

    loop {

    }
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
    let key = match &expr.body {
        ExpressionBody::Literal(Literal::Int(_)) => bs.fs.fds.new_type(Type::scalar(Scalar::Integral)),
        ExpressionBody::Literal(Literal::Float(_)) => {
            bs.fs.fds.new_type(Type::scalar(Scalar::Rational))
        }
        ExpressionBody::Literal(Literal::String(_)) => bs.fs.fds.new_type(Type::scalar(Scalar::String)),
        ExpressionBody::Literal(Literal::Boolean(_)) => {
            bs.fs.fds.new_type(Type::scalar(Scalar::Boolean))
        }
        ExpressionBody::Literal(Literal::Array(elems)) => {
            let elem_ty = bs.fs.fds.new_type(Type::top());
            for elem in elems {
                let this_elem_ty = type_check_expr(elem, bs);
                bs.fs
                    .fds
                    .types
                    .unify_var_var(elem_ty, this_elem_ty)
                    .unwrap();
            }
            let outer_dim = bs.fs.fds.new_dim(Dim::Constant(elems.len()));
            let array_ty = bs.fs.fds.new_type(Type::array_lit(outer_dim));
            bs.fs
                .add_constraint(Constraint::ArrayOf { elem_ty, array_ty });

            array_ty
        }
        ExpressionBody::Indexed(Indexed { array, indicies }) => {
            let array_ty = type_check_expr(array, bs);
            let ret_ty = bs.fs.fds.new_type(Type::top());
            bs.fs.add_constraint(Constraint::IndexFrom {
                array_ty,
                ret_ty,
                index: indicies.iter().map(From::from).collect(),
            });

            ret_ty
        }
        ExpressionBody::Ident(ident) => match bs.resolve_ident(ident) {
            DimOrTypeKey::DimKey(dim_key) => bs.fs.fds.new_type(Type::scalar(Scalar::Integral)),
            DimOrTypeKey::TypeKey(type_key) => type_key,
        },
        ExpressionBody::Call(Call { func, args }) => {
            let args_ty = args
                .iter()
                .map(|arg| type_check_expr(arg, bs))
                .collect::<Vec<_>>();
            let ret_ty = bs.fs.fds.new_type(Type::top());

            bs.fs.add_constraint(Constraint::Call {
                func: func.name.as_str(),
                args_ty,
                ret_ty,
            });

            ret_ty
        }
        ExpressionBody::Range(start, end) => {
            let start_ty = type_check_expr(start, bs);
            bs.fs
                .fds
                .types
                .unify_var_value(start_ty, Type::scalar(Scalar::Integral))
                .unwrap();
            let end_ty = type_check_expr(end, bs);
            bs.fs
                .fds
                .types
                .unify_var_value(end_ty, Type::scalar(Scalar::Integral))
                .unwrap();
            let dkey = bs.fs.fds.new_dim(Dim::Top);
            bs.fs
                .fds
                .new_type(Type::arrayed(Scalar::Integral, vec![dkey]))
        }
    };

    expr.typ.set(Some(key));

    key
}
