use std::fmt;

use ena::unify::InPlaceUnificationTable;
use serde::{Deserialize, Serialize};

use crate::{
    TypeKey, VariableRef, typing::{
        functions::{FuncInstance, FuncType},
        types::{Dim, ResolvedType, Scalar, Type, TypeContext},
    },
};

pub trait TypeRenderer {
    fn render(&mut self, ty: Type) -> ResolvedType;
}

pub trait TypeKeyRenderer: TypeRenderer {
    fn get_ty(&mut self, key: TypeKey) -> Type;
    fn render_key(&mut self, key: TypeKey) -> ResolvedType {
        let ty = self.get_ty(key);
        self.render(ty)
    }
    fn render_func(&mut self, func: &FuncInstance) -> RenderedFunc {
        let args = func.args.iter().map(|tk| self.render_key(*tk)).collect();
        let ret = self.render_key(func.ret);
        RenderedFunc { args, ret }
    }
}

impl TypeRenderer for TypeContext {
    fn render(&mut self, ty: Type) -> ResolvedType {
        let scalar = self.scalar.probe_value(ty.scalar);
        let dims = ty
            .dims
            .as_ref()
            .map(|dims| dims.iter().map(|&dim| self.dim.probe_value(dim)).collect());

        ResolvedType { scalar, dims }
    }
}

impl TypeRenderer for InPlaceUnificationTable<TypeKey> {
    fn render(&mut self, ty: Type) -> ResolvedType {
        self.context.render(ty)
    }
}

impl TypeKeyRenderer for InPlaceUnificationTable<TypeKey> {
    fn get_ty(&mut self, key: TypeKey) -> Type {
        self.probe_value(key)
    }
}

impl fmt::Debug for ResolvedType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", self.scalar)?;
        if let Some(dims) = &self.dims {
            if !dims.is_empty() {
                write!(f, "[")?;
                for (i, d) in dims.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{:?}", d)?;
                }
                write!(f, "]")?;
            }
        } else {
            write!(f, "[*]")?;
        }

        Ok(())
    }
}

impl fmt::Debug for Scalar {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Scalar::Top => write!(f, "?"),
            Scalar::Integral => write!(f, "int"),
            Scalar::Rational => write!(f, "float"),
            Scalar::String => write!(f, "string"),
            Scalar::Boolean => write!(f, "bool"),
            Scalar::TyVar(i) => write!(f, "@{i}"),
            Scalar::Unit => write!(f, "()"),
        }
    }
}

impl fmt::Debug for Dim {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Dim::Top => write!(f, "?"),
            Dim::Constant(n) => write!(f, "{n}"),
            Dim::Variable(VariableRef::Local(i)) => write!(f, "#{}", i.raw()),
            Dim::Variable(VariableRef::Global(i)) => write!(f, "G{}", i.raw()),
            Dim::Variable(VariableRef::Dim(i)) => write!(f, "dim{}", i.raw()),
            Dim::Dynamic => write!(f, "*"),
        }
    }
}

pub struct Types<'a, S: AsRef<str>>(pub &'a FuncType<S>);

impl<'a, S: AsRef<str>> fmt::Debug for Types<'a, S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "(")?;
        for (i, (_name, arg)) in self.0.args.iter().enumerate() {
            if i > 0 {
                write!(f, ", ")?;
            }
            write!(f, "{:?}", arg)?;
        }
        write!(f, ")")?;

        if self.0.ret.scalar != Scalar::Unit {
            write!(f, " -> {:?}", self.0.ret)?;
        }

        Ok(())
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct RenderedFunc {
    pub args: Vec<ResolvedType>,
    pub ret: ResolvedType,
}

impl fmt::Debug for RenderedFunc {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "(")?;
        for (i, arg) in self.args.iter().enumerate() {
            if i > 0 {
                write!(f, ", ")?;
            }
            write!(f, "{:?}", arg)?;
        }
        write!(f, ")")?;
        if self.ret.scalar != Scalar::Unit {
            write!(f, " -> {:?}", self.ret)?;
        }
        Ok(())
    }
}
