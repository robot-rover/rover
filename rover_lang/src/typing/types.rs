use ena::unify::{InPlace, InPlaceUnificationTable, Snapshot, UnifyKey, UnifyValue};
use hashbrown::HashMap;
use multimap::MultiMap;

use crate::{typing::check::{TypeEnvironment, TypeScope}};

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

        impl From<usize> for $type {
            fn from(value: usize) -> Self {
                Self(value.try_into().unwrap())
            }
        }

        impl From<$type> for usize {
            fn from(value: $type) -> Self {
                value.0 as usize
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
    Unit,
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

#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedType {
    pub scalar: Scalar,
    pub dims: Vec<Dim>,
}

impl ResolvedType {
    pub fn scalar(sc: Scalar) -> Self {
        ResolvedType { scalar: sc, dims: Vec::new() }
    }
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

    // TODO: Get rid of a lot of these?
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
pub struct FuncType<'a> {
    pub args: Vec<(&'a str, ResolvedType)>,
    pub generics: Vec<&'a str>,
    pub named_dims: Vec<&'a str>,
    pub ret: ResolvedType,
}

// TODO: better way to name builtin args
static NO_NAME: &str = "<no_name>";

impl<'a> FuncType<'a> {
    pub fn new_simple(args: Vec<Scalar>, ret: Scalar) -> Self {
        let args = args.into_iter().map(ResolvedType::scalar).map(|ty| (NO_NAME, ty)).collect();
        let ret = ResolvedType::scalar(ret);

        FuncType {
            args,
            ret,
            generics: Vec::new(),
            named_dims: Vec::new(),
        }
    }

    pub fn instantiate(&self, vals: &mut InPlaceUnificationTable<TypeKey>) -> FuncInstance {
        let ty_vars: Vec<ScalarKey> = (0..self.generics.len()).map(|_| {
            vals.context.scalar.new_key(Scalar::Top)
        }).collect();
        let dim_vars: Vec<DimKey> = (0..self.named_dims.len()).map(|_| {
            vals.context.dim.new_key(Dim::Top)
        }).collect();
        let mut subst_type = |ty: &ResolvedType| {
            let scalar = if let Scalar::TyVar(i) = ty.scalar {
                ty_vars[i as usize]
            } else {
                vals.context.scalar.new_key(ty.scalar)
            };
            let dims = ty.dims.iter().map(|d| {
                if let &Dim::Variable(i) = d {
                    dim_vars[i as usize]
                } else {
                    vals.context.dim.new_key(*d)
                }
            }).collect();

            let ty = Type { scalar, dims: Some(dims) };
            vals.new_key(ty)
        };
        let args = self.args.iter().map(|(_, ty)| subst_type(ty)).collect();
        let ret = subst_type(&self.ret);
        FuncInstance { args, ret }
    }
}

pub struct FuncInstance {
    pub args: Vec<TypeKey>,
    pub ret: TypeKey,
}

// impl <'ast> TypeEnvironment<'ast> for FuncType<'ast> {
//     fn new_dim(&mut self, dim: Dim) -> DimKey {
//         let key = self.dims.len().try_into().unwrap();
//         self.dims.push(dim);
//         key
//     }
//
//     fn new_scalar(&mut self, sc: Scalar) -> ScalarKey {
//         let key = self.scalars.len().try_into().unwrap();
//         self.scalars.push(sc);
//         key
//     }
//
//     fn new_type(&mut self, ty: Type) -> TypeKey {
//         let key = self.types.len().try_into().unwrap();
//         self.types.push(ty);
//         key
//     }
//
//     fn get_or_create_var_dim(&mut self, name: &'ast str) -> DimKey {
//         self.named_dims.iter().find(|(n, _dk)| *n == name).map(|(_n, dk)| *dk).unwrap_or_else(|| {
//             let var_idx = self.named_dims.len().try_into().unwrap();
//             self.new_dim(Dim::Variable(var_idx))
//         })
//     }
//
//     fn get_scalar(&mut self, _name: &'ast str) -> Option<ScalarKey> {
//         None
//     }
// }

pub enum Builtins {}

impl Builtins {
    pub fn get_types<'ast>() -> TypeEnvironment<'ast> {
        let mut ty_env = TypeEnvironment::default();

        for (name, scalar) in [
            ("int", Scalar::Integral),
            ("float", Scalar::Rational),
            ("str", Scalar::String),
            ("bool", Scalar::Boolean),
        ] {
            ty_env.type_scope().new_parsed_type(name, scalar);
        }

        ty_env
    }

    pub fn get_funcs<'a>() -> MultiMap<&'a str, FuncType<'a>> {
        let mut funcs = MultiMap::new();
        funcs.insert("print", FuncType::new_simple(vec![Scalar::Top], Scalar::Unit));

        for ty in [Scalar::Integral, Scalar::Rational] {
            for symbol in ["+", "-", "*", "/"] {
                funcs.insert(symbol, Self::get_binary(ResolvedType::scalar(ty)));
            }

            for symbol in ["+", "-"] {
                funcs.insert(symbol, Self::get_unary(ResolvedType::scalar(ty)));
            }
        }

        funcs
    }

    fn get_binary<'a>(ty: ResolvedType) -> FuncType<'a> {
        FuncType {
            generics: vec![],
            args: vec![(NO_NAME, ty.clone()), (NO_NAME, ty.clone())],
            ret: ty,
            named_dims: vec![],
        }
    }

    fn get_unary<'a>(ty: ResolvedType) -> FuncType<'a> {
        FuncType {
            generics: vec![],
            args: vec![(NO_NAME, ty.clone())],
            ret: ty,
            named_dims: vec![],
        }
    }
}

