use ena::unify::InPlaceUnificationTable;
use hashbrown::HashMap;

use crate::parser::ast::*;

use super::types::{Dim, DimKey, FuncType, Scalar, Type, TypeKey};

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

#[derive(Clone, Debug)]
pub enum Constraint<'ast> {
    ArrayOf {
        elem_ty: TypeKey,
        array_ty: TypeKey,
        extra_dims: usize,
    },
    IndexFrom {
        array_ty: TypeKey,
        ret_ty: TypeKey,
        index: Vec<IndexKind>,
    },
    Call {
        func: &'ast str,
        args_ty: Vec<TypeKey>,
        ret_ty: TypeKey,
    },
    UnifyDims {
        dims: [DimKey; 2],
    }
}

impl<'ast> Constraint<'ast> {
    pub fn get_type_keys(&self) -> Vec<&TypeKey> {
        match self {
            Constraint::ArrayOf { elem_ty, array_ty, .. } => vec![elem_ty, array_ty],
            Constraint::IndexFrom { array_ty, ret_ty, .. } => vec![array_ty, ret_ty],
            Constraint::Call { args_ty, ret_ty, .. } => args_ty.iter().chain(std::iter::once(ret_ty)).collect(),
            Constraint::UnifyDims { .. } => vec![],
        }
    }

    pub fn get_type_keys_mut(&mut self) -> Vec<&mut TypeKey> {
        match self {
            Constraint::ArrayOf { elem_ty, array_ty, .. } => vec![elem_ty, array_ty],
            Constraint::IndexFrom { array_ty, ret_ty, .. } => vec![array_ty, ret_ty],
            Constraint::Call { args_ty, ret_ty, .. } => args_ty.iter_mut().chain(std::iter::once(ret_ty)).collect(),
            Constraint::UnifyDims { .. } => vec![],
        }
    }

}

#[derive(Clone, Debug, Default)]
pub struct FuncDefScope<'ast> {
    types_vis: im::HashMap<&'ast str, TypeKey>,
    pub types: InPlaceUnificationTable<TypeKey>,

    dims_vis: HashMap<&'ast str, DimKey>,
    pub constraints: Vec<Constraint<'ast>>,
}

impl<'ast> FuncDefScope<'ast> {
    fn parse_src_dim(&mut self, dim: &'ast SrcDim) -> DimKey {
        match dim {
            &SrcDim::Sized(size) => self
                .types
                .context
                .new_key(Dim::Constant(size.try_into().unwrap())),
            SrcDim::Generic(ident) => {
                let dims_vis_length = self.dims_vis.len();

                *self.dims_vis.entry(ident.name.as_str()).or_insert_with(|| {
                    let var_idx = dims_vis_length.try_into().unwrap();
                    self.types.context.new_key(Dim::Variable(var_idx))
                })
            }
            SrcDim::Elided => self.new_dim(Dim::Top),
        }
    }

    pub fn parse_type_sig(&mut self, sig: &'ast TypeSig) -> TypeKey {
        let TypeSig { scalar, dims } = sig;
        let elem_ty = *self.types_vis.get(scalar.name.as_str()).unwrap();

        if !dims.is_empty() {
            let dims: Vec<DimKey> = dims.iter().map(|dim| self.parse_src_dim(dim)).collect();

            let extra_dims = dims.len().try_into().unwrap();

            let array_ty = self.new_type(Type::arrayed(Scalar::Top, dims));
            self.constraints
                .push(Constraint::ArrayOf { elem_ty, array_ty, extra_dims });
            array_ty
        } else {
            elem_ty
        }
    }

    pub fn new_type(&mut self, ty: Type) -> TypeKey {
        self.types.new_key(ty)
    }

    pub fn new_named_type(&mut self, name: &'ast str, ty: Type) -> TypeKey {
        let tkey = self.types.new_key(ty);
        self.types_vis.insert(name, tkey);
        tkey
    }

    pub fn new_named_dim(&mut self, name: &'ast str, arg_idx: usize) {
        let dkey = self
            .types
            .context
            .new_key(Dim::Variable(arg_idx.try_into().unwrap()));
        self.dims_vis.insert(name, dkey);
    }

    pub fn resolve_named_dim(&mut self, ident: &str) -> DimKey {
        *self.dims_vis.get(ident).unwrap()
    }

    pub fn new_dim(&mut self, dim: Dim) -> DimKey {
        self.types.context.new_key(dim)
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
        self.fds.constraints.push(constraint);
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
            .map(|sig| self.fs.fds.parse_type_sig(sig))
            .unwrap_or_else(|| self.fs.fds.new_type(Type::top()));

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
