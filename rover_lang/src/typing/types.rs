use ena::unify::{InPlace, InPlaceUnificationTable, Snapshot, UnifyKey, UnifyValue};
use index_vec::IndexSlice;
use itertools::Itertools;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{VariableRef, error::Span, indices::DimVarKey, typing::format::TypeRenderer};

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

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Dim {
    Top,
    Constant(u32),
    Variable(DimVarKey),
}

impl Dim {
    // pub fn subst_ty_vars(self, dim_args: &IndexSlice<DimVarKey, [Dim]>) -> Dim {
    //     match self {
    //         Dim::Variable(idx) => dim_args[idx],
    //         other => other,
    //     }
    // }
    //
    // pub fn variable(idx: usize) -> Self {
    //     Dim::Variable(idx.into())
    // }
}

impl UnifyValue for Dim {
    type Error = ();
    type Context = ();
    fn unify_values(value1: &Self, value2: &Self, _context: &mut ()) -> Result<Self, Self::Error> {
        match [*value1, *value2] {
            [Dim::Top, d] | [d, Dim::Top] => Ok(d),
            [Dim::Constant(c1), Dim::Constant(c2)] if c1 == c2 => Ok(Dim::Constant(c1)),
            [Dim::Variable(v1), Dim::Variable(v2)] if v1 == v2 => Ok(Dim::Variable(v1)),
            _ => Err(()),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DimKey(u32);
impl_unify_key!(DimKey, Dim, "DimKey");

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
        ResolvedType { scalar: Scalar::Top, dims: None }
    }

    pub fn subst_ty_vars(&self, type_args: &[Scalar]) -> ResolvedType {
        ResolvedType {
            scalar: self.scalar.subst_ty_vars(type_args),
            dims: self
                .dims.clone()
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
    pub dims: Vec<bool>,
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
                Ok((Some(oks), errs, d1.len()))
            }
        } else {
            Ok((d1.as_ref().or(d2.as_ref()).cloned(), vec![], 0))
        };

        match (scalar, dims) {
            (Ok(scalar), Ok((dims, dim_errs, _ndim))) if dim_errs.is_empty() => {
                context.commit(snapshot);
                Ok(Type { scalar, dims })
            }
            (scalar_res, dims_res) => {
                let scalar = scalar_res.is_err();
                let (dimensionality, dims) = match dims_res {
                    Ok((_dims, errs, len)) => {
                        let mut dims = vec![false; len];
                        for err in errs {
                            dims[err] = true
                        }
                        (false, dims)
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
