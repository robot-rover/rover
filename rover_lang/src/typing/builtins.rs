use std::sync::LazyLock;

use index_vec::index_vec;
use serde::{Deserialize, Serialize};

use crate::{
    Dim,
    parser::ast::Ident,
    typing::{
        functions::FuncType,
        scope::{TypeEnvironment, TypeScope},
        types::{ResolvedType, Scalar},
    },
};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub enum Builtin {
    Print,
    BinaryNumeric { kind: BinaryNumeric, integral: bool },
    UnaryNumeric { kind: UnaryNumeric, integral: bool },
    Not,
    StringEqual { negate: bool },
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub enum BinaryNumeric {
    Add,
    Subtract,
    Multiply,
    Divide,
    Compare { kind: CompareKind, invert: bool },
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub enum CompareKind {
    Less,
    Greater,
    Equal,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub enum UnaryNumeric {
    Identity,
    Negate,
}

impl Builtin {
    pub fn get_types<'ast>() -> TypeEnvironment<'ast> {
        let mut ty_env = TypeEnvironment::default();

        for (name, scalar) in [
            ("int", Scalar::Integral),
            ("float", Scalar::Rational),
            ("bool", Scalar::Boolean),
        ] {
            ty_env.as_scope().new_parsed_type(name, scalar);
        }

        ty_env
    }
}

pub static BUILTINS: LazyLock<Vec<(Builtin, &'static str, FuncType<&'static Ident>)>> =
    LazyLock::new(|| {
        let mut funcs = Vec::new();
        funcs.push((
            Builtin::Print,
            "print",
            FuncType {
                args: vec![(
                    "printee",
                    ResolvedType {
                        scalar: Scalar::Integral,
                        dims: Some(vec![Dim::Variable(0.into())]),
                    },
                )],
                generics: vec![],
                named_dims: index_vec!["L"],
                in_dims: 1,
                ret: ResolvedType::scalar(Scalar::Unit),
            },
        ));

        for (integral, sc) in [(true, Scalar::Integral), (false, Scalar::Rational)] {
            let binary_arith = FuncType::new_simple(vec![sc; 2], sc);
            funcs.push((
                Builtin::BinaryNumeric {
                    kind: BinaryNumeric::Add,
                    integral,
                },
                "+",
                binary_arith.clone(),
            ));
            funcs.push((
                Builtin::BinaryNumeric {
                    kind: BinaryNumeric::Subtract,
                    integral,
                },
                "-",
                binary_arith.clone(),
            ));
            funcs.push((
                Builtin::BinaryNumeric {
                    kind: BinaryNumeric::Multiply,
                    integral,
                },
                "*",
                binary_arith.clone(),
            ));
            funcs.push((
                Builtin::BinaryNumeric {
                    kind: BinaryNumeric::Divide,
                    integral,
                },
                "/",
                binary_arith,
            ));

            let unary_arith = FuncType::new_simple(vec![sc], sc);
            funcs.push((
                Builtin::UnaryNumeric {
                    kind: UnaryNumeric::Identity,
                    integral,
                },
                "+",
                unary_arith.clone(),
            ));
            funcs.push((
                Builtin::UnaryNumeric {
                    kind: UnaryNumeric::Negate,
                    integral,
                },
                "-",
                unary_arith,
            ));

            let binary_logical = FuncType::new_simple(vec![sc; 2], Scalar::Boolean);
            let bl = |kind, invert| Builtin::BinaryNumeric {
                kind: BinaryNumeric::Compare { kind, invert },
                integral,
            };
            funcs.push((bl(CompareKind::Equal, false), "==", binary_logical.clone()));
            funcs.push((bl(CompareKind::Equal, true), "!=", binary_logical.clone()));
            funcs.push((bl(CompareKind::Less, false), "<", binary_logical.clone()));
            funcs.push((bl(CompareKind::Greater, false), ">", binary_logical.clone()));
            funcs.push((bl(CompareKind::Greater, true), "<=", binary_logical.clone()));
            funcs.push((bl(CompareKind::Less, true), ">=", binary_logical));
        }

        funcs.push((
            Builtin::Not,
            "!",
            FuncType::new_simple(vec![Scalar::Boolean], Scalar::Boolean),
        ));

        // TODO:
        // let string_logical = FuncType::new_simple(vec![Scalar::String; 2], Scalar::Boolean);
        // funcs.push((
        //     Builtin::StringEqual { negate: false },
        //     "==",
        //     string_logical.clone(),
        // ));
        // funcs.push((Builtin::StringEqual { negate: true }, "!=", string_logical));

        funcs
            .into_iter()
            .map(|(b, n, t)| {
                (
                    b,
                    n,
                    t.convert_idents(|name| {
                        Box::leak(
                            Ident {
                                name: name.to_string(),
                                span: 0..0,
                            }
                            .into(),
                        ) as &'static Ident
                    }),
                )
            })
            .collect()
    });
