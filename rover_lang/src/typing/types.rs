use ena::unify::{InPlace, InPlaceUnificationTable, Snapshot, UnifyKey, UnifyValue};
use hashbrown::HashMap;
use itertools::Itertools;
use multimap::MultiMap;

use crate::parser::ast::*;

use super::{check::{FuncDefScope, FuncDefScopeFrozen}, constraints::Constraint};

macro_rules! impl_unify_key {
    ($type:ty, $val:ty, $tag:expr) => {
        impl UnifyKey for $type {
            type Value = $val;
            fn index(&self) -> u32 {
                self.0
            }
            fn from_index(u: u32) -> Self {
                Self(u)
            }
            fn tag() -> &'static str {
                $tag
            }
        }
    };
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Scalar {
    Top,
    Integral,
    Rational,
    String,
    Boolean,
    TyVar(u8),
}

impl UnifyValue for Scalar {
    type Error = ();
    type Context = ();
    fn unify_values(
            value1: &Self,
            value2: &Self,
            _context: &mut (),
        ) -> Result<Self, Self::Error>
    {
        match (value1, value2) {
            (Scalar::Top, s) | (s, Scalar::Top) => Ok(*s),
            (s1, s2) if s1 == s2 => Ok(*s1),
            _ => return Err(()),
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct ScalarKey(u32);
impl_unify_key!(ScalarKey, Scalar, "ScalarKey");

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
impl_unify_key!(DimKey, Dim, "DimKey");

#[derive(Clone, Debug, PartialEq)]
pub struct Type {
    pub scalar: ScalarKey,
    pub dims: Option<Vec<DimKey>>,
}

#[derive(Clone, Debug, Default)]
pub struct TypeContext {
    pub dim: InPlaceUnificationTable<DimKey>,
    pub scalar: InPlaceUnificationTable<ScalarKey>,
}
type TypeContextSnapshot = (Snapshot<InPlace<DimKey>>, Snapshot<InPlace<ScalarKey>>);

impl TypeContext {
    pub fn new_type(&mut self, scalar: Scalar, dims: Option<Vec<Dim>>) -> Type {
        let scalar = self.scalar.new_key(scalar);
        let dims = dims.map(|v| v.into_iter().map(|d| {
            self.dim.new_key(d)
        }).collect());
        Type {
            scalar,
            dims,
        }
    }
    pub fn top(&mut self) -> Type {
        self.new_type(Scalar::Top, None)
    }

    pub fn scalar_top(&mut self) -> Type {
        self.scalar(Scalar::Top)
    }

    pub fn scalar(&mut self, scalar: Scalar) -> Type {
        self.new_type(scalar, Some(vec![]))
    }

    pub fn array(&mut self, n_dims: u8) -> Type {
        let dims = vec![Dim::Top; n_dims as usize];
        self.new_type(Scalar::Top, Some(dims))
    }

    pub fn range(&mut self, dim: Dim) -> Type {
        self.new_type(Scalar::Integral, Some(vec![dim]))
    }

    pub fn snapshot(&mut self) -> TypeContextSnapshot {
        (self.dim.snapshot(), self.scalar.snapshot())
    }

    pub fn commit(&mut self, snapshot: TypeContextSnapshot) {
        self.dim.commit(snapshot.0);
        self.scalar.commit(snapshot.1);
    }

    pub fn rollback_to(
        &mut self,
        snapshot: TypeContextSnapshot,
    ) {
        self.dim.rollback_to(snapshot.0);
        self.scalar.rollback_to(snapshot.1);
    }
}

impl UnifyValue for Type {
    type Error = ();
    type Context = TypeContext;

    fn unify_values(
        value1: &Self,
        value2: &Self,
        context: &mut Self::Context,
    ) -> Result<Self, Self::Error> {
        let &Type {
            scalar: s1,
            dims: ref d1,
        } = value1;
        let &Type {
            scalar: s2,
            dims: ref d2,
        } = value2;

        let snapshot = context.snapshot();

        let scalar = context.scalar.unify_var_var(s1, s2).map(|()| s1);

        let dims = if let (Some(d1), Some(d2)) = (d1, d2) {
            if d1.len() != d2.len() {
                Err(())
            } else {
                d1.iter().copied().zip(d2.iter().copied()).map(|(l,r)| context.dim.unify_var_var(l, r).map(|()| l)).collect::<Result<Vec<_>, ()>>().map(|v| Some(v))
            }
        } else {
            Ok(d1.as_ref().or(d2.as_ref()).cloned())
        };

        if let (Ok(scalar), Ok(dims)) = (scalar, dims) {
            context.commit(snapshot);
            Ok(Type {
                scalar,
                dims,
            })
        } else {
            context.rollback_to(snapshot);
            Err(())
        }

    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct TypeKey(u32);
impl_unify_key!(TypeKey, Type, "TypeKey");

#[derive(Clone, Debug)]
pub struct FuncType<'ast> {
    pub generics: Vec<TypeKey>,
    pub args: Vec<TypeKey>,
    pub ret: Option<TypeKey>,

    pub fds: FuncDefScope<'ast>,
}

impl<'ast> FuncType<'ast> {
    pub fn new_simple(args: Vec<Type>, ret: Option<Type>) -> Self {
        let nargs = args.len();
        let has_ret = ret.is_some();

        let mut fds = FuncDefScope::default();

        let args: Vec<TypeKey> = args.into_iter().map(|ty| fds.new_type(ty)).collect();
        let ret = ret.map(|ty| fds.new_type(ty));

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
        fds.new_named_type(ident, *scalar);
    }

    let mut generics: Vec<TypeKey> = func_def
        .generics
        .iter()
        .map(|g|
            fds.new_named_type(g.name.as_str(), Scalar::Top)
        ).collect();

    let mut args: Vec<TypeKey> = func_def
        .args
        .iter()
        .map(|(_, ty)| fds.parse_type_sig(ty))
        .collect();

    let mut ret = func_def.ret_type.as_ref().map(|r| fds.parse_type_sig(r));

    FuncType {
        generics,
        args,
        ret,
        fds,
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
        // [("print", FuncType::new_simple(vec![Type::top()], None))]
        [("print", FuncType::new_simple(vec![todo!()], None))]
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
        // let ty = fds.new_type(Type::top());
        let ty = fds.new_type(todo!());

        FuncType {
            generics: vec![],
            args: vec![ty, ty],
            ret: Some(ty),
            fds,
        }
    }
}

