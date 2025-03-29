use ena::unify::{UnifyKey, UnifyValue};
use hashbrown::HashMap;

use crate::parser::ast::*;

use super::check::FuncDefScope;

#[derive(Clone, Debug, PartialEq)]
pub enum Scalar {
    Top,
    Integral,
    Rational,
    String,
}

fn builtin_scalars(ident: &Ident) -> Scalar {
    match ident.name.as_str() {
        "int" => Scalar::Integral,
        "float" => Scalar::Rational,
        "str" => Scalar::String,
        _ => panic!("Invalid scalar type"),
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

#[derive(Clone, Debug, PartialEq)]
pub enum FuncSubType {
    Type(Type),
    Generic(u8),
}

#[derive(Clone, Debug, PartialEq)]
pub struct FuncType {
    num_gen: u8,
    args: Vec<FuncSubType>,
    ret: FuncSubType,
}

pub fn parse_func_type<'ast>(func_def: &'ast FuncDef, type_vis: im::HashMap<&'ast Ident, Scalar>) {
    let mut fds = FuncDefScope::default();
    for (ident, scalar) in type_vis {
        fds.new_named_type(ident, Type::Scalar(scalar));
    }

    for (idx, generic) in func_def.generics.iter().enumerate() {
        fds.new_named_type(generic, Type::Variable(idx.try_into().unwrap()));
    }
}
