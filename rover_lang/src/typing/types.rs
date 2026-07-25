use ena::unify::{InPlace, InPlaceUnificationTable, Snapshot, UnifyKey, UnifyValue};
use serde::{Deserialize, Serialize};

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

#[derive(Copy, Clone, PartialEq, Serialize, Deserialize)]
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
    fn unify_values(value1: &Self, value2: &Self, _context: &mut ()) -> Result<Self, Self::Error> {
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

#[derive(Copy, Clone, PartialEq, Serialize, Deserialize)]
pub enum Dim {
    Top,
    Constant(usize),
    Variable(u8),
    Dynamic,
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

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct ResolvedType {
    pub scalar: Scalar,
    pub dims: Vec<Dim>,
}

impl ResolvedType {
    pub fn scalar(sc: Scalar) -> Self {
        ResolvedType {
            scalar: sc,
            dims: Vec::new(),
        }
    }

    pub fn subst_ty_vars(&self, type_args: &[Scalar], dim_args: &[Dim]) -> ResolvedType {
        // TODO: this should really substitute dimensions too
        let scalar = match self.scalar {
            Scalar::Top => panic!("ResolvedType should not be Top"),
            Scalar::TyVar(idx) => type_args.get(idx as usize).cloned().unwrap(),
            other => other,
        };

        let dims = self
            .dims
            .iter()
            .map(|d| match d {
                Dim::Top => panic!("ResolvedType should not be Top"),
                Dim::Variable(idx) => dim_args.get(*idx as usize).cloned().unwrap(),
                other => *other,
            })
            .collect();

        ResolvedType { scalar, dims }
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
        let dims = dims.map(|v| v.into_iter().map(|d| self.dim.new_key(d)).collect());
        Type { scalar, dims }
    }

    // TODO: Get rid of a lot of these?
    pub fn top(&mut self) -> Type {
        self.new_type(Scalar::Top, None)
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

    pub fn rollback_to(&mut self, snapshot: TypeContextSnapshot) {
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
                d1.iter()
                    .copied()
                    .zip(d2.iter().copied())
                    .map(|(l, r)| context.dim.unify_var_var(l, r).map(|()| l))
                    .collect::<Result<Vec<_>, ()>>()
                    .map(|v| Some(v))
            }
        } else {
            Ok(d1.as_ref().or(d2.as_ref()).cloned())
        };

        if let (Ok(scalar), Ok(dims)) = (scalar, dims) {
            context.commit(snapshot);
            Ok(Type { scalar, dims })
        } else {
            context.rollback_to(snapshot);
            Err(())
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct TypeKey(u32);
impl_unify_key!(TypeKey, Type, "TypeKey");
