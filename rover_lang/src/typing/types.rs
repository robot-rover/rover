use ena::unify::{InPlace, InPlaceUnificationTable, Snapshot, UnifyKey, UnifyValue};
use hashbrown::HashMap;
use multimap::MultiMap;

use crate::{parser::ast::*, typing::check::{TypeEnvironment, parse_type_sig}};

use super::check::FuncDefScope;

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

#[derive(Clone, Debug, Default)]
pub struct FuncType<'a> {
    pub generics: Vec<(&'a str, TypeKey)>,
    pub args: Vec<(&'a str, TypeKey)>,
    pub named_dims: Vec<(&'a str, DimKey)>,
    pub ret: Option<TypeKey>,
    pub types: Vec<Type>,
    pub scalars: Vec<Scalar>,
    pub dims: Vec<Dim>,
}

static NO_NAME: &str = "<no_name>";

impl<'a> FuncType<'a> {
    pub fn new_simple(args: Vec<Scalar>, ret: Option<Scalar>) -> Self {
        let _nargs = args.len();
        let _has_ret = ret.is_some();

        let mut scalars = args;
        let mut types = (0..scalars.len()).map(|sk| Type { scalar: sk.into(), dims: Some(vec![]) }).collect::<Vec<_>>();
        let args = (0..types.len()).map(|idx| (NO_NAME, TypeKey::from(idx))).collect::<Vec<_>>();
        let ret = ret.map(|sc| {
            let idx = types.len();
            scalars.push(sc);
            types.push(Type { scalar: ScalarKey::from(idx), dims: Some(vec![]) });

            TypeKey::from(idx)
        });

        FuncType {
            args,
            ret,
            types,
            scalars,
            ..Default::default()
        }
    }
}

impl <'ast> TypeEnvironment<'ast> for FuncType<'ast> {
    fn new_dim(&mut self, dim: Dim) -> DimKey {
        let key = self.dims.len().try_into().unwrap();
        self.dims.push(dim);
        key
    }

    fn new_scalar(&mut self, sc: Scalar) -> ScalarKey {
        let key = self.scalars.len().try_into().unwrap();
        self.scalars.push(sc);
        key
    }

    fn new_type(&mut self, ty: Type) -> TypeKey {
        let key = self.types.len().try_into().unwrap();
        self.types.push(ty);
        key
    }

    fn get_or_create_var_dim(&mut self, name: &'ast str) -> DimKey {
        self.named_dims.iter().find(|(n, _dk)| *n == name).map(|(_n, dk)| *dk).unwrap_or_else(|| {
            let var_idx = self.named_dims.len().try_into().unwrap();
            self.new_dim(Dim::Variable(var_idx))
        })
    }

    fn get_scalar(&mut self, _name: &'ast str) -> Option<ScalarKey> {
        None
    }
}

pub fn parse_func_type<'ast>(
    func_def: &'ast FuncDef,
    _type_vis: &HashMap<&'ast str, Scalar>,
) -> FuncType<'ast> {
    let mut ft = FuncType::default();

    // TODO: Better way to extend fs idents
    // for (ident, scalar) in type_vis {
    //     let sk = ft.new_scalar(*scalar);
    //     ft.new_type(Type { scalar: sk, dims: None });
    // }

    ft.generics = func_def
        .generics
        .iter()
        .map(|g| {
            let sk = ft.new_scalar(Scalar::Top);
            let tk = ft.new_type(Type { scalar: sk, dims: None });
            (g.name.as_str(), tk)
        }).collect();

    ft.args = func_def
        .args
        .iter()
        .map(|(ident, ty)| (ident.name.as_str(), parse_type_sig(&mut ft, ty)))
        .collect();

    ft.ret = func_def.ret_type.as_ref().map(|r| parse_type_sig(&mut ft, r));

    ft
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

    pub fn get_funcs<'a>() -> HashMap<&'a str, FuncType<'a>> {
        [("print", FuncType::new_simple(vec![Scalar::Top], None))]
            .into_iter()
            .chain(
                ["+", "-", "*", "/"]
                    .into_iter()
                    .map(|op| (op, Builtins::get_bin())),
            )
            .collect()
    }

    fn get_bin<'a>() -> FuncType<'a> {
        FuncType {
            generics: vec![],
            args: vec![(NO_NAME, 0.into()), (NO_NAME, 0.into())],
            ret: Some(0.into()),
            types: vec![Type { scalar: 0.into(), dims: Some(vec![]) }],
            scalars: vec![Scalar::Top],
            dims: vec![],
            named_dims: vec![],

        }
    }
}

