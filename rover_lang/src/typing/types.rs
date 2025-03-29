use ena::unify::{UnifyKey, UnifyValue};
use hashbrown::HashMap;

use crate::parser::ast::*;

use super::check::FuncDefScope;

#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Scalar {
    Top,
    Integral,
    Rational,
    String,
    Boolean,
}

pub struct Builtins {
    int_ident: Ident,
    float_ident: Ident,
    str_ident: Ident,
    bool_ident: Ident,
    print_ident: Ident,
}

impl Builtins {
    pub fn new() -> Self {
        Self {
            int_ident: Ident {
                name: "int".to_string(),
            },
            float_ident: Ident {
                name: "float".to_string(),
            },
            str_ident: Ident {
                name: "str".to_string(),
            },
            bool_ident: Ident {
                name: "bool".to_string(),
            },
            print_ident: Ident {
                name: "print".to_string(),
            },
        }
    }

    pub fn get_types(&self) -> HashMap<&Ident, Scalar> {
        [
            (&self.int_ident, Scalar::Integral),
            (&self.float_ident, Scalar::Rational),
            (&self.str_ident, Scalar::String),
            (&self.bool_ident, Scalar::Boolean),
        ]
        .into_iter()
        .collect()
    }

    pub fn get_funcs(&self) -> HashMap<&Ident, FuncType> {
        let mut fds = FuncDefScope::default();
        let arg_ty = fds.new_type(Type::Top);
        let print_func = FuncType { generics: vec![], args: vec![arg_ty], ret: None, fds };
        [
            (&self.print_ident, print_func),
        ]
        .into_iter()
        .collect()
    }
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Dim {
    Top,
    Constant(usize),
    Variable(u8),
    ManyTop,
}

impl UnifyValue for Dim {
    type Error = ();
    fn unify_values(value1: &Self, value2: &Self) -> Result<Self, Self::Error> {
        todo!()
    }
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct DimKey(u32);

impl UnifyKey for DimKey {
    type Value = Dim;
    fn index(&self) -> u32 {
        self.0
    }
    fn from_index(u: u32) -> Self {
        Self(u)
    }
    fn tag() -> &'static str {
        "DimKey"
    }
}

//#[derive(Clone, Debug, PartialEq)]
//pub enum Type {
//    Arrayed(Arrayed),
//    Function { args: Vec<Type>, ret: Box<Type> },
//}

#[derive(Clone, Debug, PartialEq)]
pub enum Type {
    Top,
    Scalar(Scalar),
    Array { scalar: TypeKey, dims: Vec<DimKey> },
}

impl From<Scalar> for Type {
    fn from(value: Scalar) -> Self {
        Type::Scalar(value)
    }
}

impl UnifyValue for Type {
    type Error = ();

    fn unify_values(value1: &Self, value2: &Self) -> Result<Self, Self::Error> {
        todo!()
    }
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct TypeKey(u32);

impl<'a> UnifyKey for TypeKey {
    type Value = Type;

    fn index(&self) -> u32 {
        self.0
    }

    fn from_index(u: u32) -> Self {
        Self(u)
    }

    fn tag() -> &'static str {
        "TypeKey"
    }
}

#[derive(Debug)]
pub struct FuncType<'ast> {
    generics: Vec<TypeKey>,
    args: Vec<TypeKey>,
    ret: Option<TypeKey>,
    fds: FuncDefScope<'ast>,
}

pub fn parse_func_type<'ast>(
    func_def: &'ast FuncDef,
    type_vis: &HashMap<&'ast Ident, Scalar>,
) -> FuncType<'ast> {
    let mut fds = FuncDefScope::default();
    // TODO: Better way to extend fs idents
    for (ident, scalar) in type_vis {
        fds.new_named_type(ident, Type::Scalar(*scalar));
    }

    // TODO: How to tell between type generics and dim generics
    let generics = func_def
        .generics
        .iter()
        .map(|g| fds.new_named_type(g, Type::Top))
        .collect();

    let args = func_def
        .args
        .iter()
        .map(|(_, ty)| fds.parse_type_sig(ty))
        .collect();

    let ret = func_def.ret_type.as_ref().map(|r| fds.parse_type_sig(r));

    FuncType {
        generics,
        args,
        ret,
        fds,
    }
}
