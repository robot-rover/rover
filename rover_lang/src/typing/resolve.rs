use hashbrown::HashMap;
use multimap::MultiMap;

use crate::{parser::ast::*, typing::constraints::solve_constraints};

use super::{
    check::{BlockScope, DimOrTypeKey, FuncScope, ModScope},
    constraints::Constraint,
    types::{Builtins, Dim, FuncType, Scalar, Type, TypeKey, parse_func_type},
};

pub fn check_program<'ast>(prog: &'ast Program) {
    let default_vis = Builtins::get_types();

    let mut functions: HashMap<&'ast str, FuncType> = HashMap::new();
    functions.extend(Builtins::get_funcs());
    functions.extend(
        prog.functions
            .iter()
            .map(|f| (f.name.name.as_str(), parse_func_type(f, &default_vis))),
    );

    let mut ms = ModScope { functions };

    for func in &prog.functions {
        let mut fs = walk_func::<FuncScope>(func, &mut ms);

        solve_constraints(&mut fs);
    }
}

impl<'ast, 'm> Walk<'ast, 'm> for FuncScope<'ast, 'm> {
    type Context = &'m mut ModScope<'ast>;
    type BlockContext<'f>
        = BlockScope<'ast, 'm, 'f>
    where
        'm: 'f;

    fn visit_function(mc: Self::Context, func: &'ast FuncDef) -> Self {
        println!("Typechecking {:?}", func.name);
        let mut fs = FuncScope::new(mc);

        // TODO: Probably better to create a reborrowable type that combines
        // unification table with a hashmap (utilizing im and unification table snapshots)
        for (name, typ) in Builtins::get_types() {
            fs.fds.new_named_type(name, typ);
        }

        fs
    }

    fn init_block<'f>(fc: &'f mut Self, func: &'ast FuncDef) -> Self::BlockContext<'f>
    where
        'ast: 'f,
    {
        let mut bs = BlockScope::new(fc);

        for (_, ident) in func.generics.iter().enumerate() {
            bs.fs.fds.new_named_type(ident.name.as_str(), Scalar::Top);
        }

        for (name, typ) in &func.args {
            bs.new_ident(name, false, Some(typ));
        }

        for (name, dim) in bs.fs.fds.get_named_dims() {
            bs.new_dim_ident(name, dim);
        }

        bs
    }

    fn sub_block<'nb, 'f: 'nb>(
        bc: &'nb mut Self::BlockContext<'f>,
        parent_stmt: &'ast Statement,
    ) -> Self::BlockContext<'nb> {
        if let Statement::ForLoop(for_loop) = parent_stmt {
            let mut inner_bc = bc.reborrow();
            inner_bc.new_ident(&for_loop.var, false, None);
            inner_bc
        } else {
            bc.reborrow()
        }
    }

    fn visit_stmt<'f>(bc: &mut Self::BlockContext<'f>, stmt: &'ast Statement)
    where
        'ast: 'm,
        'm: 'f,
    {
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

    fn visit_expr<'f>(_bc: &mut Self::BlockContext<'f>, _expr: &'ast Expression)
    where
        'ast: 'f,
    {
    }
}

fn type_check_expr<'a, 'm, 'f>(expr: &'a Expression, bs: &mut BlockScope<'a, 'm, 'f>) -> TypeKey
where
    'a: 'm,
    'm: 'f,
{
    let key = match &expr.body {
        ExpressionBody::Literal(Literal::Int(_)) => {
            let ty = bs.fs.fds.types.context.scalar(Scalar::Integral);
            bs.fs.fds.new_type(ty)
        }
        ExpressionBody::Literal(Literal::Float(_)) => {
            let ty = bs.fs.fds.types.context.scalar(Scalar::Rational);
            bs.fs.fds.new_type(ty)
        }
        ExpressionBody::Literal(Literal::String(_)) => {
            let ty = bs.fs.fds.types.context.scalar(Scalar::String);
            bs.fs.fds.new_type(ty)
        }
        ExpressionBody::Literal(Literal::Boolean(_)) => {
            let ty = bs.fs.fds.types.context.scalar(Scalar::Boolean);
            bs.fs.fds.new_type(ty)
        }
        ExpressionBody::Literal(Literal::Array(elems)) => {
            let elem_ty = bs.fs.fds.types.context.top();
            let elem_tk = bs.fs.fds.new_type(elem_ty);
            for elem in elems {
                let this_elem_tk = type_check_expr(elem, bs);
                bs.fs
                    .fds
                    .types
                    .unify_var_var(elem_tk, this_elem_tk)
                    .unwrap();
            }
            let elem_ty = bs.fs.fds.types.probe_value_ref(elem_tk);
            let elem_sk = elem_ty.scalar;
            let array_ty = Type { scalar: elem_sk, dims: None };
            let array_tk = bs.fs.fds.new_type(array_ty);
            bs.fs.add_constraint(Constraint::ArrayOf {
                elem_ty: elem_tk,
                array_ty: array_tk,
            });

            array_tk
        }
        ExpressionBody::Indexed(Indexed { array, indicies }) => {
            let array_tk = type_check_expr(array, bs);
            let ret_ty = bs.fs.fds.types.context.top();
            let ret_tk = bs.fs.fds.new_type(ret_ty);
            bs.fs.add_constraint(Constraint::IndexFrom {
                array_ty: array_tk,
                ret_ty: ret_tk,
                index: indicies.iter().map(From::from).collect(),
            });

            ret_tk
        }
        ExpressionBody::Ident(ident) => match bs.resolve_ident(ident) {
            DimOrTypeKey::DimKey(_dim_key) => {
                let ty = bs.fs.fds.types.context.scalar(Scalar::Integral);
                bs.fs.fds.new_type(ty)
            },
            DimOrTypeKey::TypeKey(type_key) => type_key,
        },
        ExpressionBody::Call(Call { func, args }) => {
            let args_ty = args
                .iter()
                .map(|arg| type_check_expr(arg, bs))
                .collect::<Vec<_>>();
            let ret_ty = bs.fs.fds.types.context.top();
            let ret_tk = bs.fs.fds.new_type(ret_ty);

            bs.fs.add_constraint(Constraint::Call {
                func: func.name.as_str(),
                args_ty,
                ret_ty: ret_tk,
            });

            ret_tk
        }
        ExpressionBody::Range(start, end) => {
            let start_ty = type_check_expr(start, bs);
            // TODO: this gets build repeatedly? Leak?
            let range_comp_ty = bs.fs.fds.types.context.scalar(Scalar::Integral);
            let range_comp_tk = bs.fs.fds.new_type(range_comp_ty);
            bs.fs
                .fds
                .types
                .unify_var_var(start_ty, range_comp_tk)
                .unwrap();
            let end_ty = type_check_expr(end, bs);
            bs.fs
                .fds
                .types
                .unify_var_var(end_ty, range_comp_tk)
                .unwrap();
            let range_ty = bs.fs.fds.types.context.range(Dim::Top);
            bs.fs.fds.new_type(range_ty)
        }
    };

    expr.typ.set(Some(key));

    key
}
