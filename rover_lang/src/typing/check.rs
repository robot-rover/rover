use ena::unify::InPlaceUnificationTable;
use hashbrown::HashMap;

use crate::parser::ast::*;

use super::types::{Dim, DimKey, FuncType, Type, TypeKey};

#[derive(Debug, Default)]
pub struct ModScope<'ast> {
    pub functions: HashMap<&'ast Ident, FuncType<'ast>>,
}

#[derive(Debug, Clone, Copy)]
pub struct IdentKey(u32);

#[derive(Debug)]
pub struct IdentData {
    type_key: TypeKey,
    is_var: bool,
}

#[derive(Debug)]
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

#[derive(Debug)]
pub enum Constraint<'ast, 'm> {
    ArrayOf {
        elem_ty: TypeKey,
        array_ty: TypeKey,
        outer_dim: DimKey,
    },
    IndexFrom {
        array_ty: TypeKey,
        ret_ty: TypeKey,
        index: Vec<IndexKind>,
    },
    Call {
        func: &'m FuncType<'ast>,
        args_ty: Vec<TypeKey>,
        ret_ty: TypeKey,
    },
}

#[derive(Debug, Default)]
pub struct FuncDefScope<'ast> {
    types_vis: im::HashMap<&'ast Ident, TypeKey>,
    pub types: InPlaceUnificationTable<TypeKey>,

    dims_vis: HashMap<&'ast Ident, DimKey>,
    pub dims: InPlaceUnificationTable<DimKey>,
}

impl<'ast> FuncDefScope<'ast> {
    pub fn parse_src_dim(&mut self, dim: &'ast SrcDim) -> DimKey {
        match dim {
            &SrcDim::Sized(size) => self.dims.new_key(Dim::Constant(size.try_into().unwrap())),
            SrcDim::Generic(ident) => {
                *self.dims_vis.entry(ident).or_insert_with(|| {
                    let var_idx = self.dims.len().try_into().unwrap();
                    self.dims.new_key(Dim::Variable(var_idx))
                })
            },
            SrcDim::Elided => self.new_dim(Dim::Top),
        }
    }

    pub fn parse_type_sig(&mut self, sig: &'ast TypeSig) -> TypeKey {
        let TypeSig { scalar, dims } = sig;
        let scalar_ty = *dbg!(&self.types_vis).get(dbg!(scalar)).unwrap();

        if !dims.is_empty() {
            let dims = dims.iter().map(|dim| self.parse_src_dim(dim)).collect();

            self.new_type(Type::Array {
                scalar: scalar_ty,
                dims,
            })
        } else {
            scalar_ty
        }
    }

    pub fn new_type(&mut self, ty: Type) -> TypeKey {
        self.types.new_key(ty)
    }

    pub fn new_named_type(&mut self, name: &'ast Ident, ty: Type) -> TypeKey {
        let tkey = self.types.new_key(ty);
        self.types_vis.insert(name, tkey);
        tkey
    }

    pub fn new_named_dim(&mut self, name: &'ast Ident, arg_idx: usize) {
        let dkey = self
            .dims
            .new_key(Dim::Variable(arg_idx.try_into().unwrap()));
        self.dims_vis.insert(name, dkey);
    }

    pub fn resolve_named_dim(&mut self, ident: &Ident) -> DimKey {
        *self.dims_vis.get(ident).unwrap()
    }

    pub fn new_dim(&mut self, dim: Dim) -> DimKey {
        self.dims.new_key(dim)
    }
}

#[derive(Debug)]
pub struct FuncScope<'ast, 'm> {
    pub ms: &'m ModScope<'ast>,
    ident_resolve: HashMap<*const Ident, IdentKey>,
    idents: Vec<IdentData>,

    pub fds: FuncDefScope<'ast>,

    constraints: Vec<Constraint<'ast, 'm>>,
}

impl<'ast, 'm> FuncScope<'ast, 'm> {
    pub fn new(ms: &'m mut ModScope<'ast>) -> Self {
        FuncScope {
            ms,
            ident_resolve: HashMap::new(),
            idents: Vec::new(),
            fds: FuncDefScope::default(),
            constraints: Vec::new(),
        }
    }

    pub fn add_constraint(&mut self, constraint: Constraint<'ast, 'm>) {
        self.constraints.push(constraint);
    }
}

#[derive(Debug)]
pub struct BlockScope<'ast, 'm, 'f> {
    pub fs: &'f mut FuncScope<'ast, 'm>,
    ident_vis: im::HashMap<&'ast Ident, IdentKey>,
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
            .unwrap_or_else(|| self.fs.fds.new_type(Type::Top));

        self.fs.ident_resolve.insert(ident, ikey);
        self.ident_vis.insert(ident, ikey);
        self.fs.idents.push(IdentData { type_key, is_var });
    }

    pub fn resolve_ident(&mut self, ident: &Ident) -> TypeKey {
        let ikey = self.ident_vis.get(ident).unwrap();
        self.fs.ident_resolve.insert(ident, *ikey);
        self.fs.idents[ikey.0 as usize].type_key
    }

    pub fn reborrow<'nb>(&'nb mut self) -> BlockScope<'ast, 'm, 'nb> {
        BlockScope {
            fs: &mut self.fs,
            ident_vis: self.ident_vis.clone(),
        }
    }
}
