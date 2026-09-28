use serde::{Deserialize, Serialize};

use crate::typing::{
    functions::FuncType,
    scope::{TypeEnvironment, TypeScope},
    types::{ResolvedType, Scalar},
};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub enum Builtin {
    Print,
    Add,
    Subtract,
    Multiply,
    Divide,
    Equal,
    NotEqual,
    Less,
    Greater,
    LessEqual,
    GreaterEqual,
    Not,
}

impl Builtin {
    pub fn get_types<'ast>() -> TypeEnvironment<'ast> {
        let mut ty_env = TypeEnvironment::default();

        for (name, scalar) in [
            ("int", Scalar::Integral),
            ("float", Scalar::Rational),
            ("str", Scalar::String),
            ("bool", Scalar::Boolean),
        ] {
            ty_env.as_scope().new_parsed_type(name, scalar);
        }

        ty_env
    }

    pub fn get_funcs<'ast>() -> Vec<(Builtin, &'ast str, FuncType<&'ast str>)> {
        let mut funcs = Vec::new();
        funcs.push((
            Builtin::Print,
            "print",
            FuncType {
                args: vec![("printee", ResolvedType::scalar(Scalar::TyVar(0)))],
                generics: vec!["T"],
                named_dims: Vec::new(),
                ret: ResolvedType::scalar(Scalar::Unit),
            },
        ));

        for sc in [Scalar::Integral, Scalar::Rational] {
            let binary_arith = FuncType::new_simple(vec![sc; 2], sc);
            funcs.push((Builtin::Add, "+", binary_arith.clone()));
            funcs.push((Builtin::Subtract, "-", binary_arith.clone()));
            funcs.push((Builtin::Multiply, "*", binary_arith.clone()));
            funcs.push((Builtin::Divide, "/", binary_arith));

            let unary_arith = FuncType::new_simple(vec![sc], sc);
            funcs.push((Builtin::Add, "+", unary_arith.clone()));
            funcs.push((Builtin::Subtract, "-", unary_arith));

            let binary_logical = FuncType::new_simple(vec![sc; 2], Scalar::Boolean);
            funcs.push((Builtin::Equal, "==", binary_logical.clone()));
            funcs.push((Builtin::NotEqual, "!=", binary_logical.clone()));
            funcs.push((Builtin::Less, "<", binary_logical.clone()));
            funcs.push((Builtin::Greater, ">", binary_logical.clone()));
            funcs.push((Builtin::LessEqual, "<=", binary_logical.clone()));
            funcs.push((Builtin::GreaterEqual, ">=", binary_logical));
        }

        funcs.push((
            Builtin::Not,
            "!",
            FuncType::new_simple(vec![Scalar::Boolean], Scalar::Boolean),
        ));

        let string_logical = FuncType::new_simple(vec![Scalar::String; 2], Scalar::Boolean);
        funcs.push((Builtin::Equal, "==", string_logical.clone()));
        funcs.push((Builtin::NotEqual, "!=", string_logical));

        funcs
    }
}
