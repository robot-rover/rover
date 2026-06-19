use ena::unify::InPlaceUnificationTable;
use multimap::MultiMap;

use crate::{TypeKey, typing::{scope::{TypeEnvironment, TypeScope}, types::{Dim, DimKey, ResolvedType, Scalar, ScalarKey, Type}}};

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
            funcs.insert(symbol, FuncType::new_simple(vec![Scalar::Boolean], Scalar::Boolean));
        }

        for symbol in ["==", "!="] {
            funcs.insert(symbol, FuncType::new_simple(vec![Scalar::String; 2], Scalar::Boolean));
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

