use ena::unify::{InPlaceUnificationTable, UnifyKey, UnifyValue};
use hashbrown::HashMap;
use itertools::Itertools;
use multimap::MultiMap;

use crate::parser::ast::*;

use super::{check::{FuncDefScope, FuncDefScopeFrozen}, constraints::Constraint};

#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Scalar {
    Top,
    Integral,
    Rational,
    String,
    Boolean,
}

impl Scalar {
    pub fn unify_values(s1: Scalar, s2: Scalar) -> Result<Scalar, ()> {
        match (s1, s2) {
            (Scalar::Top, s) | (s, Scalar::Top) => Ok(s),
            (s1, s2) if s1 == s2 => Ok(s1),
            _ => return Err(()),
        }
    }
}

pub enum Builtins {}

impl Builtins {
    pub fn get_types() -> HashMap<&'static str, Scalar> {
        [
            ("int", Scalar::Integral),
            ("float", Scalar::Rational),
            ("str", Scalar::String),
            ("bool", Scalar::Boolean),
        ]
        .into_iter()
        .collect()
    }

    pub fn get_funcs<'a>() -> MultiMap<&'a str, FuncType<'a>> {
        [("print", FuncType::new_simple(vec![Type::top()], None))]
            .into_iter()
            .chain(
                ["+", "-", "*", "/"]
                    .into_iter()
                    .map(|op| (op, Builtins::get_bin())),
            )
            .collect()
    }

    fn get_bin<'a>() -> FuncType<'a> {
        let mut fds = FuncDefScope::default();
        let ty = fds.new_type(Type::top());
        let (fds, ty_map, _d_map) = fds.freeze();

        let ty = *ty_map.get(&ty).unwrap();

        FuncType {
            generics: vec![],
            args: vec![ty, ty],
            ret: Some(ty),
            fds,
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Dim {
    Top,
    Constant(usize),
    Variable(u8),
}

impl UnifyValue for Dim {
    type Error = ();
    type Context = ();
    fn unify_values(value1: &Self, value2: &Self, _context: &mut ()) -> Result<Self, Self::Error> {
        match (value1, value2) {
            (Dim::Top, d) | (d, Dim::Top) => Ok(*d),
            (Dim::Constant(c1), Dim::Constant(c2)) if c1 == c2 => Ok(Dim::Constant(*c1)),
            (Dim::Variable(v1), Dim::Variable(v2)) if v1 == v2 => Ok(Dim::Variable(*v1)),
            _ => Err(()),
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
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

impl From<usize> for DimKey {
    fn from(value: usize) -> Self {
        DimKey(value.try_into().unwrap())
    }
}

impl From<DimKey> for usize {
    fn from(value: DimKey) -> Self {
        value.0 as usize
    }
}

//#[derive(Clone, Debug, PartialEq)]
//pub enum Type {
//    Arrayed(Arrayed),
//    Function { args: Vec<Type>, ret: Box<Type> },
//}

#[derive(Clone, Debug, PartialEq)]
pub struct Type {
    pub scalar: Scalar,
    pub dims: Vec<DimKey>,
    pub can_expand_dims: bool,
}

impl Type {
    pub fn top() -> Self {
        Self {
            scalar: Scalar::Top,
            dims: vec![],
            can_expand_dims: true,
        }
    }

    pub fn scalar_top() -> Self {
        Self::scalar(Scalar::Top)
    }

    pub fn scalar(scalar: Scalar) -> Self {
        Type {
            scalar,
            dims: vec![],
            can_expand_dims: false,
        }
    }

    pub fn range(dim: DimKey) -> Self {
        Type {
            scalar: Scalar::Integral,
            dims: vec![dim],
            can_expand_dims: false,
        }
    }

    pub fn arrayed(scalar: Scalar, dims: Vec<DimKey>) -> Self {
        Type {
            scalar,
            dims,
            can_expand_dims: true,
        }
    }

    pub fn array_lit(top_dim: DimKey) -> Self {
        Type {
            scalar: Scalar::Top,
            dims: vec![top_dim],
            can_expand_dims: true,
        }
    }
}

impl UnifyValue for Type {
    type Error = ();
    type Context = InPlaceUnificationTable<DimKey>;

    fn unify_values(
        value1: &Self,
        value2: &Self,
        context: &mut Self::Context,
    ) -> Result<Self, Self::Error> {
        let &Type {
            scalar: s1,
            dims: ref d1,
            can_expand_dims: e1,
        } = value1;
        let &Type {
            scalar: s2,
            dims: ref d2,
            can_expand_dims: e2,
        } = value2;

        let scalar = Scalar::unify_values(s1, s2)?;

        let dim_snapshot = context.snapshot();
        let dims = d1
            .iter()
            .copied()
            .zip_longest(d2.iter().copied())
            .map(|either| match either {
                itertools::EitherOrBoth::Both(l, r) => context.unify_var_var(l, r).map(|()| l),
                itertools::EitherOrBoth::Left(l) if e2 => Ok(l),
                itertools::EitherOrBoth::Right(r) if e1 => Ok(r),
                _ => Err(()),
            })
            .collect::<Result<Vec<_>, ()>>();

        let Ok(dims) = dims else {
            context.rollback_to(dim_snapshot);
            return Err(());
        };

        context.commit(dim_snapshot);

        Ok(Type {
            scalar,
            dims,
            can_expand_dims: e1 && e2,
        })
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct TypeKey(u32);

impl From<usize> for TypeKey {
    fn from(value: usize) -> Self {
        TypeKey(value.try_into().unwrap())
    }
}

impl From<TypeKey> for usize {
    fn from(value: TypeKey) -> Self {
        value.0 as usize
    }
}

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

#[derive(Clone, Debug)]
pub struct FuncType<'ast> {
    pub generics: Vec<TypeKey>,
    pub args: Vec<TypeKey>,
    pub ret: Option<TypeKey>,

    pub fds: FuncDefScopeFrozen<'ast>,
}

impl<'ast> FuncType<'ast> {
    pub fn new_simple(args: Vec<Type>, ret: Option<Type>) -> Self {
        let nargs = args.len();
        let has_ret = ret.is_some();

        let mut fds = FuncDefScope::default();

        let mut args: Vec<TypeKey> = args.into_iter().map(|ty| fds.new_type(ty)).collect();
        let mut ret = ret.map(|ty| fds.new_type(ty));

        let (fds, ty_map, _d_map) = fds.freeze();

        for k in &mut args {
            *k = *ty_map.get(k).unwrap();
        }

        if let Some(k) = &mut ret {
            *k = *ty_map.get(k).unwrap();
        }

        FuncType {
            generics: vec![],
            args,
            ret,
            fds,
        }
    }
}

pub fn parse_func_type<'ast>(
    func_def: &'ast FuncDef,
    type_vis: &HashMap<&'ast str, Scalar>,
) -> FuncType<'ast> {
    let mut fds = FuncDefScope::default();
    // TODO: Better way to extend fs idents
    for (ident, scalar) in type_vis {
        fds.new_named_type(ident, Type::scalar(*scalar));
    }

    let mut generics: Vec<TypeKey> = func_def
        .generics
        .iter()
        .map(|g| fds.new_named_type(g.name.as_str(), Type::scalar_top()))
        .collect();

    let mut args: Vec<TypeKey> = func_def
        .args
        .iter()
        .map(|(_, ty)| fds.parse_type_sig(ty))
        .collect();

    let mut ret = func_def.ret_type.as_ref().map(|r| fds.parse_type_sig(r));

    let (fds, ty_map, _d_map) = fds.freeze();

    for k in &mut generics {
        *k = *ty_map.get(k).unwrap();
    }

    for k in &mut args {
        *k = *ty_map.get(k).unwrap();
    }

    if let Some(k) = &mut ret {
        *k = *ty_map.get(k).unwrap();
    }

    FuncType {
        generics,
        args,
        ret,
        fds,
    }
}
