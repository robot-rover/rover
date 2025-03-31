use hashbrown::HashMap;

use crate::parser::ast::*;

use super::{
    check::{BlockScope, Constraint, DimOrTypeKey, FuncScope, ModScope},
    types::{Builtins, Dim, FuncType, Scalar, Type, TypeKey, parse_func_type},
};

struct RootTypes;

impl<'ast> Walk<'ast> for RootTypes {
    type FuncContext<'m> = FuncScope<'ast, 'm> where 'ast: 'm;
    type BlockContext<'m, 'f> = () where 'ast: 'm, 'm: 'f;

    fn visit_program<'m>(_prog: &'ast Program) -> Self { RootTypes }

    fn visit_function<'m>(_mc: &'m mut Self, _func: &'ast FuncDef) -> Self::FuncContext<'m> where 'ast: 'm { }

    fn init_block<'m, 'f>(
        _fc: &'f mut Self::FuncContext<'m>,
        _func: &'ast FuncDef,
    ) -> Self::BlockContext<'m, 'f> where 'ast: 'm, 'm: 'f { }

    fn sub_block<'m, 'nb, 'f: 'nb>(
        _bc: &'nb mut Self::BlockContext<'m, 'f>,
        _parent_stmt: &'ast Statement,
    ) -> Self::BlockContext<'m, 'nb> where 'ast: 'm, 'm: 'f { }

    fn visit_stmt<'m, 'f>(_bc: &mut Self::BlockContext<'m, 'f>, _stmt: &'ast Statement) where 'ast: 'm, 'm: 'f { }

    fn visit_expr<'m, 'f>(_bc: &mut Self::BlockContext<'m, 'f>, _expr: &'ast Expression) where 'ast: 'm, 'm: 'f { }
}

impl<'ast> Walk<'ast> for ModScope<'ast> {
    type FuncContext<'m>
        = FuncScope<'ast, 'm>
    where
        'ast: 'm;
    type BlockContext<'m, 'f>
        = BlockScope<'ast, 'm, 'f>
    where
        'ast: 'm,
        'm: 'f;

    fn visit_program<'m>(prog: &'ast Program) -> Self {
        let default_vis = Builtins::get_types();

        let mut functions: HashMap<&'ast str, FuncType<'ast>> = HashMap::new();
        functions.extend(Builtins::get_funcs());
        functions.extend(
            prog.functions
                .iter()
                .map(|f| (f.name.name.as_str(), parse_func_type(f, &default_vis))),
        );

        ModScope { functions }
    }

    fn visit_function<'m>(mc: &'m mut Self, func: &'ast FuncDef) -> Self::FuncContext<'m> where 'ast: 'm {
        println!("Typechecking {:?}", func.name);
        let mut fs = FuncScope::new(mc);

        // TODO: Probably better to create a reborrowable type that combines
        // unification table with a hashmap (utilizing im and unification table snapshots)
        for (name, typ) in Builtins::get_types() {
            fs.fds.new_named_type(name, Type::scalar(typ));
        }

        fs
    }

    fn init_block<'m, 'f>(
        fc: &'f mut Self::FuncContext<'m>,
        func: &'ast FuncDef,
    ) -> Self::BlockContext<'m, 'f> where 'ast: 'm, 'm: 'f {
        let mut bs = BlockScope::new(fc);

        for (_, ident) in func.generics.iter().enumerate() {
            bs.fs.fds.new_named_type(ident.name.as_str(), Type::top());
        }

        for (name, typ) in &func.args {
            bs.new_ident(name, false, Some(typ));
        }

        for (name, dim) in bs.fs.fds.get_named_dims() {
            bs.new_dim_ident(name, dim);
        }

        bs
    }

    fn sub_block<'m, 'nb, 'f: 'nb>(
        bc: &'nb mut Self::BlockContext<'m, 'f>,
        parent_statement: &'ast Statement,
    ) -> Self::BlockContext<'m, 'nb> {
        if let Statement::ForLoop(for_loop) = parent_statement {
            let mut inner_bc = bc.reborrow();
            inner_bc.new_ident(&for_loop.var, false, None);
            inner_bc
        } else {
            bc.reborrow()
        }
    }

    fn visit_stmt<'m, 'f>(bc: &mut Self::BlockContext<'m, 'f>, stmt: &'ast Statement) where 'ast: 'm, 'm: 'f {
        match stmt {
            Statement::VarDef(var_def) => {
                bc.new_ident(&var_def.name, false, var_def.typ.as_ref());

                type_check_expr(&var_def.value, bc);
            }
            Statement::Void(expression) => {
                type_check_expr(expression, bc);
            }
            Statement::Assign(assign) => {
                // TODO: ensure this is an lvalue
                type_check_expr(&assign.target, bc);
                type_check_expr(&assign.value, bc);
            }
            Statement::ForLoop(for_loop) => {
                type_check_expr(&for_loop.range, bc);
            }
            Statement::WhileLoop(while_loop) => {
                type_check_expr(&while_loop.cond, bc);
            }
            Statement::IfStmt(if_stmt) => {
                type_check_expr(&if_stmt.cond, bc);
            }
            Statement::Ret(expression) => {
                type_check_expr(expression, bc);
            }
            Statement::Empty => {}
        }
    }

    fn visit_expr<'m, 'f>(_bc: &mut Self::BlockContext<'m, 'f>, _expr: &'ast Expression) where 'ast: 'm, 'm: 'f {}
}

fn type_check_expr<'a, 'm, 'f>(expr: &'a Expression, bs: &mut BlockScope<'a, 'm, 'f>) -> TypeKey {
    let key = match &expr.body {
        ExpressionBody::Literal(Literal::Int(_)) => {
            bs.fs.fds.new_type(Type::scalar(Scalar::Integral))
        }
        ExpressionBody::Literal(Literal::Float(_)) => {
            bs.fs.fds.new_type(Type::scalar(Scalar::Rational))
        }
        ExpressionBody::Literal(Literal::String(_)) => {
            bs.fs.fds.new_type(Type::scalar(Scalar::String))
        }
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
            DimOrTypeKey::DimKey(_dim_key) => bs.fs.fds.new_type(Type::scalar(Scalar::Integral)),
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
