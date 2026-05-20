use std::collections::VecDeque;

use ena::unify::InPlaceUnificationTable;
use hashbrown::HashMap;
use multimap::MultiMap;

use crate::{parser::ast::*, typing::types::ScalarKey};

use super::{
    constraints::Constraint,
    types::{Dim, DimKey, FuncType, Scalar, Type, TypeKey},
};

#[derive(Debug, Default)]
pub struct ModScope<'ast> {
    pub functions: HashMap<&'ast str, FuncType<'ast>>,
}

#[derive(Debug, Clone, Copy)]
pub struct IdentKey(u32);

#[derive(Debug, Clone, Copy)]
pub enum DimOrTypeKey {
    DimKey(DimKey),
    TypeKey(TypeKey),
}

#[derive(Debug)]
pub struct IdentData {
    key: DimOrTypeKey,
    is_var: bool,
}

#[derive(Clone, Debug)]
pub enum IndexKind {
    Reduce,
    Keep,
    New,
}

impl From<&Index> for IndexKind {
    fn from(value: &Index) -> Self {
        match value {
            Index::Single(_) => IndexKind::Reduce,
            Index::Sliced(_, _) => IndexKind::Keep,
            Index::Broadcast => IndexKind::New,
        }
    }
}
#[derive(Clone, Debug, Default)]
pub struct FuncDefScope<'ast> {
    types_vis: im::HashMap<&'ast str, ScalarKey>,
    pub types: InPlaceUnificationTable<TypeKey>,

    dims_vis: HashMap<&'ast str, DimKey>,
    pub constraints: VecDeque<Constraint<'ast>>,
}

pub trait TypeEnvironment<'ast> {
    fn new_dim(&mut self, dim: Dim) -> DimKey;
    fn new_scalar(&mut self, sc: Scalar) -> ScalarKey;
    fn new_type(&mut self, ty: Type) -> TypeKey;

    fn get_or_create_var_dim(&mut self, name: &'ast str) -> DimKey;
    fn get_scalar(&mut self, name: &'ast str) -> Option<ScalarKey>;
}

pub struct Parented<'p, 'ast: 'p, P, S>
where P: TypeEnvironment<'ast>,
    S: TypeEnvironment<'ast>,
{
    pub parent: &'p mut P,
    pub self_env: S,
    _phantom: std::marker::PhantomData<&'ast ()>,
}

impl <'p, 'ast, P, S> TypeEnvironment<'ast> for Parented<'p, 'ast, P, S>
where P: TypeEnvironment<'ast>,
    S: TypeEnvironment<'ast>,
{
    fn new_dim(&mut self, dim: Dim) -> DimKey {
        self.self_env.new_dim(dim)
    }
    fn new_scalar(&mut self, sc: Scalar) -> ScalarKey {
        self.self_env.new_scalar(sc)
    }
    fn new_type(&mut self, ty: Type) -> TypeKey {
        self.self_env.new_type(ty)
    }
    fn get_or_create_var_dim(&mut self, name: &'ast str) -> DimKey {
        if let Some(dk) = self.self_env.get_or_create_var_dim(name) {
            dk
        } else {
            self.parent.get_or_create_var_dim(name)
        }
    }
    fn get_scalar(&mut self, name: &'ast str) -> Option<ScalarKey> {
        self.self_env.get_scalar(name).or_else(|| {
            self.parent.get_scalar(name)
        })
    }
}

fn parse_src_dim<'ast, T: TypeEnvironment<'ast>>(ty_env: &mut T, dim: &'ast SrcDim) -> DimKey {
    match dim {
        &SrcDim::Sized(size) => ty_env.new_dim(Dim::Constant(size.try_into().unwrap())),
        SrcDim::Generic(ident) => ty_env.get_or_create_var_dim(ident.name.as_str()),
        SrcDim::Elided => ty_env.new_dim(Dim::Top),
    }
}

pub fn parse_type_sig<'ast, T: TypeEnvironment<'ast>>(ty_env: &mut T, sig: &'ast TypeSig) -> TypeKey {
    let TypeSig { scalar, dims } = sig;
    let scalar = ty_env.get_scalar(scalar.name.as_str()).unwrap();
    let dims: Vec<DimKey> = dims.iter().map(|dim| parse_src_dim(ty_env, dim)).collect();

    let ty = Type { scalar, dims: Some(dims) };
    ty_env.new_type(ty)
}

impl <'ast> TypeEnvironment<'ast> for FuncDefScope<'ast> {
    fn new_dim(&mut self, dim: Dim) -> DimKey {
        self.types.context.dim.new_key(dim)
    }

    fn new_scalar(&mut self, sc: Scalar) -> ScalarKey {
        self.types.context.scalar.new_key(sc)
    }

    fn new_type(&mut self, ty: Type) -> TypeKey {
        self.types.new_key(ty)
    }

    fn get_or_create_var_dim(&mut self, name: &'ast str) -> DimKey {
        let dim_vis_length = self.dims_vis.len();

        *self.dims_vis.entry(name).or_insert_with(|| {
            self.types
            .context
            .dim
            .new_key(Dim::Variable(dim_vis_length.try_into().unwrap()))
        })
    }

    fn get_scalar(&mut self, name: &'ast str) -> Option<ScalarKey> {
        self.types_vis.get(name).cloned()
    }
}

impl<'ast> FuncDefScope<'ast> {
    pub fn new_type(&mut self, ty: Type) -> TypeKey {
        self.types.new_key(ty)
    }

    pub fn new_named_type(&mut self, name: &'ast str, sc: Scalar) -> TypeKey {
        let sk = self.types.context.scalar.new_key(sc);
        self.types_vis.insert(name, sk);
        let ty = Type { scalar: sk, dims: None };
        self.new_type(ty)
    }

    pub fn new_named_dim(&mut self, name: &'ast str, arg_idx: usize) {
        let dkey = self
            .types
            .context
            .dim
            .new_key(Dim::Variable(arg_idx.try_into().unwrap()));
        self.dims_vis.insert(name, dkey);
    }

    pub fn resolve_named_dim(&mut self, ident: &str) -> DimKey {
        *self.dims_vis.get(ident).unwrap()
    }

    pub fn new_dim(&mut self, dim: Dim) -> DimKey {
        self.types.context.dim.new_key(dim)
    }

    pub fn get_named_dims(&self) -> Vec<(&'ast str, DimKey)> {
        self.dims_vis.iter().map(|(&s, &k)| (s, k)).collect()
    }
}

#[derive(Debug)]
pub struct FuncScope<'ast, 'm> {
    pub ms: &'m ModScope<'ast>,
    ident_resolve: HashMap<*const Ident, IdentKey>,
    idents: Vec<IdentData>,

    pub fds: FuncDefScope<'ast>,
}

impl<'ast, 'm> FuncScope<'ast, 'm> {
    pub fn new(ms: &'m mut ModScope<'ast>) -> Self {
        FuncScope {
            ms,
            ident_resolve: HashMap::new(),
            idents: Vec::new(),
            fds: FuncDefScope::default(),
        }
    }

    pub fn add_constraint(&mut self, constraint: Constraint<'ast>) {
        self.fds.constraints.push_back(constraint);
    }
}

#[derive(Debug)]
pub struct BlockScope<'ast, 'm, 'f> {
    pub fs: &'f mut FuncScope<'ast, 'm>,
    ident_vis: im::HashMap<&'ast str, IdentKey>,
}

impl<'ast, 'm, 'f> BlockScope<'ast, 'm, 'f> {
    pub fn new(fs: &'f mut FuncScope<'ast, 'm>) -> Self {
        BlockScope {
            fs,
            ident_vis: im::HashMap::new(),
        }
    }

    pub fn new_ident(&mut self, ident: &'ast Ident, is_var: bool, typ: Option<&'ast TypeSig>) {
        let ikey = IdentKey(self.fs.idents.len().try_into().expect("Too many idents"));

        let type_key = typ
            .map(|sig| parse_type_sig(&mut self.fs.fds, sig))
            .unwrap_or_else(|| {
                let tk = self.fs.fds.types.context.top();
                self.fs.fds.new_type(tk)
            });

        self.fs.ident_resolve.insert(ident, ikey);
        self.ident_vis.insert(ident.name.as_str(), ikey);
        self.fs.idents.push(IdentData {
            key: DimOrTypeKey::TypeKey(type_key),
            is_var,
        });
    }

    pub fn new_dim_ident(&mut self, ident: &'ast str, key: DimKey) {
        let ikey = IdentKey(self.fs.idents.len().try_into().expect("Too many idents"));

        self.ident_vis.insert(ident, ikey);
        self.fs.idents.push(IdentData {
            key: DimOrTypeKey::DimKey(key),
            is_var: false,
        });
    }

    pub fn resolve_ident(&mut self, ident: &Ident) -> DimOrTypeKey {
        let ikey = self.ident_vis.get(ident.name.as_str()).unwrap();
        self.fs.ident_resolve.insert(ident, *ikey);
        self.fs.idents[ikey.0 as usize].key
    }

    pub fn reborrow<'nb>(&'nb mut self) -> BlockScope<'ast, 'm, 'nb> {
        BlockScope {
            fs: &mut self.fs,
            ident_vis: self.ident_vis.clone(),
        }
    }
}
