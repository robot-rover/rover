use std::cmp::{Ordering, max, min};

use ena::unify::{InPlace, InPlaceUnificationTable, Snapshot, UnifyKey, UnifyValue};
use itertools::Itertools;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{error::Span, indices::DimVarKey, typing::format::{TypeKeyRenderer, TypeRenderer}};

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
                Self(value.try_into().expect("Too many keys"))
            }
        }

        impl From<$type> for usize {
            fn from(value: $type) -> Self {
                value.0 as usize
            }
        }
    };
}

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Scalar {
    Top,
    Integral,
    Rational,
    Boolean,
    TyVar(u32),
    Unit,
}

impl Scalar {
    pub fn subst_ty_vars(self, type_args: &[Scalar]) -> Scalar {
        match self {
            Scalar::TyVar(idx) => type_args[idx as usize],
            other => other,
        }
    }

    pub fn ty_var(idx: usize) -> Self {
        Scalar::TyVar(u32::try_from(idx).expect("Too many variables"))
    }
}

impl UnifyValue for Scalar {
    type Error = ();
    type Context = ();
    fn unify_values(value1: &Self, value2: &Self, _context: &mut ()) -> Result<Self, Self::Error> {
        match [*value1, *value2] {
            [Scalar::Top, s] | [s, Scalar::Top] => Ok(s),
            [s1, s2] if s1 == s2 => Ok(s1),
            _other => return Err(()),
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct ScalarKey(u32);
impl_unify_key!(ScalarKey, Scalar, "ScalarKey");

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Priority {
    Sibling = 0,
    Assignment = 1,
    Declaration = 2,
}

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Dim {
    Top,
    Constant(u32),
    Variable(DimVarKey),
    Dynamic,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum DimPrio {
    Top,
    Constant(u32, Priority),
    Variable(DimVarKey, Priority),
    Dynamic,
}

impl DimPrio {
    pub fn priority(&self) -> Option<Priority> {
        match *self {
            DimPrio::Top => None,
            DimPrio::Constant(_, prio) => Some(prio),
            DimPrio::Variable(_, prio) => Some(prio),
            DimPrio::Dynamic => None,
        }
    }

    pub fn max_priority(&self, priority: Priority) -> Self {
        match *self {
            DimPrio::Top | DimPrio::Dynamic => unreachable!(),
            DimPrio::Constant(c, p) => DimPrio::Constant(c, min(p, priority)),
            DimPrio::Variable(dvk, p) => DimPrio::Variable(dvk, min(p, priority)),
        }
    }
}

impl From<DimPrio> for Dim {
    fn from(value: DimPrio) -> Self {
        match value {
            DimPrio::Top => Dim::Top,
            DimPrio::Constant(c, _) => Dim::Constant(c),
            DimPrio::Variable(dvk, _) => Dim::Variable(dvk),
            DimPrio::Dynamic => Dim::Dynamic,
        }
    }
}

impl From<Dim> for DimPrio {
    fn from(value: Dim) -> Self {
        match value {
            Dim::Top => DimPrio::Top,
            Dim::Constant(c) => DimPrio::Constant(c, Priority::Declaration),
            Dim::Variable(dvk) => DimPrio::Variable(dvk, Priority::Declaration),
            Dim::Dynamic => DimPrio::Dynamic,
        }
    }
}

impl UnifyValue for DimPrio {
    type Error = ();
    type Context = ();
    fn unify_values(value1: &Self, value2: &Self, _context: &mut ()) -> Result<Self, Self::Error> {
        if let (DimPrio::Top, other) | (other, DimPrio::Top) = (*value1, *value2) {
            return Ok(other);
        }
        if let (Some(p1), Some(p2)) = (value1.priority(), value2.priority()) {
            match p1.cmp(&p2) {
                Ordering::Less => { return Ok(*value2) },
                Ordering::Equal => {},
                Ordering::Greater => { return Ok(*value1) },
            }
        }
        if let (DimPrio::Constant(c1, p1), DimPrio::Constant(c2, p2)) = (*value1, *value2) && c1 == c2 {
            return Ok(DimPrio::Constant(c1, max(p1, p2)));
        }
        if let (DimPrio::Variable(v1, p1), DimPrio::Variable(v2, p2)) = (*value1, *value2) && v1 == v2 {
            return Ok(DimPrio::Variable(v1, max(p1, p2)));
        }
        if let (DimPrio::Dynamic, other) | (other, DimPrio::Dynamic) = (*value1, *value2) {
            if other == DimPrio::Dynamic {
                return Ok(DimPrio::Dynamic);
            }
            if let Some(prio) = other.priority() && prio < Priority::Declaration {
                return Ok(DimPrio::Dynamic);
            }
        }
        Err(())
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DimKey(u32);
impl_unify_key!(DimKey, DimPrio, "DimKey");

#[derive(Clone, Debug, PartialEq)]
pub struct Type {
    pub scalar: ScalarKey,
    pub dims: Option<Vec<DimKey>>,
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ResolvedType {
    pub scalar: Scalar,
    pub dims: Option<Vec<Dim>>,
}

impl ResolvedType {
    pub fn new(scalar: Scalar, dims: Vec<Dim>) -> Self {
        ResolvedType {
            scalar,
            dims: Some(dims),
        }
    }

    pub fn new_with_op(scalar: Scalar, dims: Option<Vec<Dim>>) -> Self {
        ResolvedType { scalar, dims }
    }

    pub fn get_dims(&self) -> &Vec<Dim> {
        self.dims
            .as_ref()
            .expect("Dims should be resolved at this point")
    }

    pub fn scalar(sc: Scalar) -> Self {
        Self::new(sc, Vec::new())
    }

    pub fn unit() -> Self {
        Self::scalar(Scalar::Unit)
    }

    pub fn top() -> Self {
        ResolvedType {
            scalar: Scalar::Top,
            dims: None,
        }
    }

    pub fn subst_ty_vars(&self, type_args: &[Scalar]) -> ResolvedType {
        ResolvedType {
            scalar: self.scalar.subst_ty_vars(type_args),
            dims: self.dims.clone(),
        }
    }

    pub fn is_generic(&self) -> bool {
        let is_scalar_generic = matches!(self.scalar, Scalar::TyVar(_));
        let is_dims_generic = self
            .get_dims()
            .iter()
            .any(|&d| matches!(d, Dim::Variable(_)));
        is_scalar_generic || is_dims_generic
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
        let dims = dims.map(|v| v.into_iter().map(|d| self.dim.new_key(d.into())).collect());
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

#[derive(Debug, Clone, Serialize, Deserialize, Error)]
// TODO: manually implement display
#[error("Error unifying inner and outer types")]
pub struct TypeUnificationError<T> {
    // Deeper in the syntax tree (from atoms)
    pub inner: T,
    // Shallower in the syntax tree (from places)
    pub outer: T,

    // Scalars don't match
    pub scalar: bool,
    // number of dimensions don't match
    pub dimensionality: bool,
    // Dims don't match
    pub dims: Vec<usize>,
}

impl TypeUnificationError<TypeKey> {
    pub fn deref<R: TypeKeyRenderer>(
        self,
        renderer: &mut R
    ) -> TypeUnificationError<Type> {
        let Self {
            inner,
            outer,
            scalar,
            dimensionality,
            dims,
        } = self;
        let inner = renderer.get_ty(inner);
        let outer = renderer.get_ty(outer);
        TypeUnificationError {
            inner, outer, scalar, dimensionality, dims
        }
    }
}

impl TypeUnificationError<Type> {
    pub fn render<R: TypeRenderer>(
        self,
        renderer: &mut R,
        inner_span: Span,
        outer_span: Span,
    ) -> TypeUnificationError<(ResolvedType, Span)> {
        let Self {
            inner,
            outer,
            scalar,
            dimensionality,
            dims,
        } = self;
        let inner = (renderer.render(inner), inner_span);
        let outer = (renderer.render(outer), outer_span);
        TypeUnificationError {
            inner,
            outer,
            scalar,
            dimensionality,
            dims,
        }
    }
}

impl UnifyValue for Type {
    type Error = TypeUnificationError<Type>;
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
                let (oks, errs) = d1
                    .iter()
                    .copied()
                    .zip_eq(d2.iter().copied())
                    .enumerate()
                    .map(|(idx, (l, r))| match context.dim.unify_var_var(l, r) {
                        Ok(()) => Ok(l),
                        Err(()) => Err(idx),
                    })
                    .partition_result();
                Ok((Some(oks), errs))
            }
        } else {
            Ok((d1.as_ref().or(d2.as_ref()).cloned(), vec![]))
        };

        match (scalar, dims) {
            (Ok(scalar), Ok((dims, dim_errs))) if dim_errs.is_empty() => {
                context.commit(snapshot);
                Ok(Type { scalar, dims })
            }
            (scalar_res, dims_res) => {
                let scalar = scalar_res.is_err();
                let (dimensionality, dims) = match dims_res {
                    Ok((_dims, errs)) => {
                        (false, errs)
                    }
                    Err(()) => (true, vec![]),
                };
                context.rollback_to(snapshot);
                Err(TypeUnificationError {
                    scalar,
                    dims,
                    inner: value1.clone(),
                    outer: value2.clone(),
                    dimensionality,
                })
            }
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct TypeKey(u32);
impl_unify_key!(TypeKey, Type, "TypeKey");
