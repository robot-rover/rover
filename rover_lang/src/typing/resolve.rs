use std::{collections::VecDeque, iter, mem};

use hashbrown::HashMap;

use crate::parser::ast::*;

use super::{
    check::{BlockScope, Constraint, DimOrTypeKey, FuncScope, ModScope},
    types::{Builtins, Dim, FuncType, Scalar, Type, TypeKey, parse_func_type},
};

pub fn check_program<'ast>(prog: &'ast Program) {
    let default_vis = Builtins::get_types();

    let mut functions: HashMap<&'ast str, FuncType<'ast>> = HashMap::new();
    functions.extend(Builtins::get_funcs());
    functions.extend(
        prog.functions
            .iter()
            .map(|f| (f.name.name.as_str(), parse_func_type(f, &default_vis))),
    );

    let mut ms = ModScope { functions };

    for func in &prog.functions {
        let mut fs = walk_func::<FuncScope>(func, &mut ms);
    }
}

pub fn solve_constraints(fs: &mut FuncScope) {
    let mut constraints: Vec<Constraint> = mem::take(&mut fs.fds.constraints);
    let mut dirty = vec![true; constraints.len()];
    let mut queue: VecDeque<usize> = (0..constraints.len()).collect();

    // Root all the type keys so we have one canonical key for each set
    for c in &mut constraints {
        for key in c.get_type_keys_mut() {
            *key = fs.fds.types.find(*key);

            // TODO: root dims as well
        }
    }

    while let Some(c_idx) = queue.pop_front() {
        assert!(dirty[c_idx], "Constraint queued but not dirty!");
        dirty[c_idx] = false;

        match &constraints[c_idx] {
            Constraint::ArrayOf { elem_ty, array_ty, extra_dims } => {
                let elem = fs.fds.types.probe_value(*elem_ty);
                let mut array = fs.fds.types.probe_value(*array_ty);

                let mut changed_array = false;
                if !elem.can_expand_dims {
                    let min_array_dims = elem.dims.len() + extra_dims;
                    if array.dims.len() < min_array_dims {
                        assert!(array.can_expand_dims, "Can't expand array dims");
                        array.dims.splice(0..0, std::iter::repeat_with(|| fs.fds.types.context.new_key(Dim::Top)).take(min_array_dims - array.dims.len()));
                        changed_array = true;
                    }

                    if array.can_expand_dims {
                        array.can_expand_dims = false;
                        changed_array = true;
                    }

                    for i in 0..elem.dims.len() {
                        let elem_dim = elem.dims[i];
                        let array_dim = array.dims[i + extra_dims];
                        // TODO: Unify dims or manually make equal
                    }
                }
            },
            Constraint::IndexFrom { array_ty, ret_ty, index } => {
            },
            Constraint::Call { func, args_ty, ret_ty } => {
            },
        }
    }


}


impl<'ast, 'm> Walk<'ast, 'm> for FuncScope<'ast, 'm> {
    type Context = &'m mut ModScope<'ast>;
    type BlockContext<'f>
        = BlockScope<'ast, 'm, 'f> where 'm: 'f;

    fn visit_function(mc: Self::Context, func: &'ast FuncDef) -> Self {
        println!("Typechecking {:?}", func.name);
        let mut fs = FuncScope::new(mc);

        // TODO: Probably better to create a reborrowable type that combines
        // unification table with a hashmap (utilizing im and unification table snapshots)
        for (name, typ) in Builtins::get_types() {
            fs.fds.new_named_type(name, Type::scalar(typ));
        }

        fs
    }

    fn init_block<'f>(
        fc: &'f mut Self,
        func: &'ast FuncDef,
    ) -> Self::BlockContext<'f> where 'ast: 'f {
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

    fn visit_stmt<'f>(bc: &mut Self::BlockContext<'f>, stmt: &'ast Statement) where 'ast: 'm, 'm: 'f {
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

    fn visit_expr<'f>(_bc: &mut Self::BlockContext<'f>, _expr: &'ast Expression) where 'ast: 'f {}
}

fn type_check_expr<'a, 'm, 'f>(expr: &'a Expression, bs: &mut BlockScope<'a, 'm, 'f>) -> TypeKey
    where 'a: 'm, 'm: 'f {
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
                .add_constraint(Constraint::ArrayOf { elem_ty, array_ty, extra_dims: 1 });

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
