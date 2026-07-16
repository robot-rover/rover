use ena::unify::InPlaceUnificationTable;
use multimap::MultiMap;
use serde::{Deserialize, Serialize};

use crate::{
    TypeKey,
    typing::{
        contract::ContractKey,
        scope::{ModuleFnKey, TypeEnvironment, TypeScope},
        types::{Dim, DimKey, ResolvedType, Scalar, ScalarKey, Type},
    },
};

index_vec::define_index_type! {
    pub struct CallKey = u32;
}
#[derive(Debug, Serialize, Deserialize, Clone, Copy)]
pub enum CallKind {
    Contract(ContractKey),
    ModuleFn(ModuleFnKey),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FuncType<S> {
    pub args: Vec<(S, ResolvedType)>,
    pub generics: Vec<S>,
    pub named_dims: Vec<S>,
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
            named_dims: Vec::new(),
        }
    }
}

impl<'a, S> FuncType<S> {
    pub fn instantiate(&self, vals: &mut InPlaceUnificationTable<TypeKey>) -> FuncInstance {
        let ty_vars: Vec<ScalarKey> = (0..self.generics.len())
            .map(|_| vals.context.scalar.new_key(Scalar::Top))
            .collect();
        let dim_vars: Vec<DimKey> = (0..self.named_dims.len())
            .map(|_| vals.context.dim.new_key(Dim::Top))
            .collect();
        let mut subst_type = |ty: &ResolvedType| {
            let scalar = if let Scalar::TyVar(i) = ty.scalar {
                ty_vars[i as usize]
            } else {
                vals.context.scalar.new_key(ty.scalar)
            };
            let dims = ty
                .dims
                .iter()
                .map(|d| {
                    if let &Dim::Variable(i) = d {
                        dim_vars[i as usize]
                    } else {
                        vals.context.dim.new_key(*d)
                    }
                })
                .collect();

            let ty = Type {
                scalar,
                dims: Some(dims),
            };
            vals.new_key(ty)
        };
        let args = self.args.iter().map(|(_, ty)| subst_type(ty)).collect();
        let ret = subst_type(&self.ret);
        FuncInstance { args, ret }
    }

    pub fn convert_idents<N: From<S>>(self) -> FuncType<N> {
        FuncType {
            args: self
                .args
                .into_iter()
                .map(|(name, ty)| (N::from(name), ty))
                .collect(),
            generics: self.generics.into_iter().map(N::from).collect(),
            named_dims: self.named_dims.into_iter().map(N::from).collect(),
            ret: self.ret,
        }
    }
}

pub struct FuncInstance {
    pub args: Vec<TypeKey>,
    pub ret: TypeKey,
}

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
            ty_env.as_scope().new_parsed_type(name, scalar);
        }

        ty_env
    }

    pub fn get_funcs<'ast>() -> MultiMap<&'ast str, FuncType<&'ast str>> {
        let mut funcs = MultiMap::new();
        funcs.insert(
            "print",
            FuncType::new_simple(vec![Scalar::Top], Scalar::Unit),
        );

        for sc in [Scalar::Integral, Scalar::Rational] {
            for symbol in ["+", "-", "*", "/"] {
                funcs.insert(symbol, FuncType::new_simple(vec![sc; 2], sc));
            }

            for symbol in ["+", "-"] {
                funcs.insert(symbol, FuncType::new_simple(vec![sc], sc));
            }

            for symbol in ["==", "!=", "<", ">", "<=", ">="] {
                funcs.insert(symbol, FuncType::new_simple(vec![sc; 2], Scalar::Boolean));
            }
        }

        for symbol in ["!"] {
            funcs.insert(
                symbol,
                FuncType::new_simple(vec![Scalar::Boolean], Scalar::Boolean),
            );
        }

        for symbol in ["==", "!="] {
            funcs.insert(
                symbol,
                FuncType::new_simple(vec![Scalar::String; 2], Scalar::Boolean),
            );
        }

        funcs
    }
}
