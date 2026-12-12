use index_vec::IndexVec;
use serde::{Deserialize, Serialize};

use crate::{
    TypeKey,
    indices::{DimVarKey, ModuleFnKey, ProgramFnKey},
    typing::{
        builtins::Builtin,
        constraints::CallConstraint,
        scope::TypeScopeParts,
        types::{Dim, DimKey, ResolvedType, Scalar, ScalarKey, Type},
    },
};

#[derive(Debug, Clone)]
pub enum CallKind<'ast> {
    Contract(CallConstraint<'ast>),
    ModuleFn {
        key: ModuleFnKey,
        generics: Vec<ScalarKey>,
        dims: IndexVec<DimVarKey, DimKey>,
        vec_dims: usize,
    },
}

#[derive(Debug, Clone)]
pub enum ModuleFnKind {
    Builtin(Builtin),
    ProgramFn(ProgramFnKey),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FuncType<S> {
    pub args: Vec<(S, ResolvedType)>,
    pub generics: Vec<S>,
    pub in_dims: usize,
    pub named_dims: IndexVec<DimVarKey, S>,
    pub ret: ResolvedType,
}

// TODO: better way to name builtin args
static NO_NAME: &str = "<no_name>";

impl<'a, S: From<&'a str>> FuncType<S> {
    pub fn new_simple(args: Vec<Scalar>, ret: Scalar) -> Self {
        let args = args
            .into_iter()
            .map(ResolvedType::scalar)
            .map(|ty| (NO_NAME.into(), ty))
            .collect();
        let ret = ResolvedType::scalar(ret);

        FuncType {
            args,
            ret,
            generics: Vec::new(),
            in_dims: 0,
            named_dims: IndexVec::new(),
        }
    }
}

impl<'a, S> FuncType<S> {
    pub fn instantiate(&self, ts: &mut TypeScopeParts) -> FuncInstance {
        let generics: Vec<ScalarKey> = (0..self.generics.len())
            .map(|_| ts.vals.context.scalar.new_key(Scalar::Top))
            .collect();
        let dims = self
            .named_dims
            .indices()
            .map(|_| ts.vals.context.dim.new_key(Dim::Top))
            .collect::<IndexVec<DimVarKey, DimKey>>();
        let mut subst_type = |ty: &ResolvedType, allow_out_dim: bool| {
            let scalar = if let Scalar::TyVar(i) = ty.scalar {
                generics[i as usize]
            } else {
                ts.vals.context.scalar.new_key(ty.scalar)
            };
            let dims = ty
                .dims
                .as_ref()
                .expect("Function arg/return types always have defined dimensionality")
                .iter()
                .map(|&d| match d {
                    Dim::Variable(i) => dims[i],
                    Dim::Constant(_) => ts.vals.context.dim.new_key(d),
                    Dim::Dynamic if allow_out_dim => {
                        let dvk = ts.dims.as_mut().unwrap().push(None);
                        ts.vals.context.dim.new_key(Dim::Variable(dvk))
                    }
                    Dim::Top | Dim::Dynamic => unreachable!(),
                })
                .collect();

            let ty = Type {
                scalar,
                dims: Some(dims),
            };
            ts.vals.new_key(ty)
        };
        let args = self
            .args
            .iter()
            .map(|(_, ty)| subst_type(ty, false))
            .collect();
        let ret = subst_type(&self.ret, true);
        FuncInstance {
            args,
            generics,
            dims,
            ret,
        }
    }

    pub fn convert_idents<F, N>(&self, mut f: F) -> FuncType<N>
    where
        F: FnMut(&S) -> N,
    {
        FuncType {
            args: self
                .args
                .iter()
                .map(|(name, ty)| (f(name), ty.clone()))
                .collect(),
            generics: self.generics.iter().map(&mut f).collect(),
            named_dims: self.named_dims.iter().map(&mut f).collect(),
            in_dims: self.in_dims,
            ret: self.ret.clone(),
        }
    }
}

pub struct FuncInstance {
    pub args: Vec<TypeKey>,
    pub generics: Vec<ScalarKey>,
    pub dims: IndexVec<DimVarKey, DimKey>,
    pub ret: TypeKey,
}
