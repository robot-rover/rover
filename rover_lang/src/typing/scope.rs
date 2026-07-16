use std::collections::VecDeque;

use ena::unify::InPlaceUnificationTable;
use index_vec::IndexVec;
use itertools::Itertools;
use multimap::MultiMap;
use serde::{Deserialize, Serialize};

use crate::{
    VariableRef,
    parser::ast::*,
    typing::{
        constraints::CallConstraint,
        contract::{Contract, ContractKey},
        format::{RenderedFunc, RenderedType},
        functions::{CallKey, CallKind, FuncInstance, FuncType},
        types::ResolvedType,
        variable::{GlobalVarKey, LocalVarKey},
    },
};

use super::{
    constraints::Constraint,
    types::{Dim, Scalar, Type, TypeKey},
};

index_vec::define_index_type! {
    pub struct ModuleFnKey = u32;
}

#[derive(Debug, Default)]
pub struct ModScope<'ast> {
    pub ty_env: TypeEnvironment<'ast>,
    pub function_vis: MultiMap<&'ast str, ModuleFnKey>,
    pub functions: IndexVec<ModuleFnKey, FuncType<&'ast str>>,
    pub globals: IndexVec<GlobalVarKey, ResolvedType>,
}

// #[derive(Debug, Clone, Copy)]
// pub struct IdentKey(u32);
//
// #[derive(Debug, Clone, Copy)]
// pub enum DimOrTypeKey {
//     DimKey(DimKey),
//     TypeKey(TypeKey),
// }
//
// #[derive(Debug)]
// pub struct IdentData {
//     key: DimOrTypeKey,
//     is_var: bool,
// }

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

#[derive(Debug, Clone)]
pub enum DimOrVar {
    Dim(Dim),
    Var(VariableRef, TypeKey),
}
impl DimOrVar {
    pub fn as_dim(&self) -> Option<Dim> {
        if let Self::Dim(d) = self {
            Some(*d)
        } else {
            None
        }
    }
}

pub type TypeVis<'ast> = im::HashMap<&'ast str, Scalar>;
pub type ValVis<'ast> = im::HashMap<&'ast str, DimOrVar>;

pub struct TypeScopeParts<'a, 'ast> {
    pub types_vis: &'a mut TypeVis<'ast>,
    pub vals_vis: &'a mut ValVis<'ast>,
    pub vals: &'a mut InPlaceUnificationTable<TypeKey>,
}
pub trait TypeScope<'ast> {
    fn as_scope<'a>(&'a mut self) -> TypeScopeParts<'a, 'ast>;
}

#[derive(Debug, Clone, Default)]
pub struct TypeEnvironment<'ast> {
    types_vis: TypeVis<'ast>,

    vals_vis: ValVis<'ast>,
    vals: InPlaceUnificationTable<TypeKey>,
}

impl<'a, 'ast> TypeScope<'ast> for TypeEnvironment<'ast> {
    fn as_scope<'b>(&'b mut self) -> TypeScopeParts<'b, 'ast> {
        TypeScopeParts {
            types_vis: &mut self.types_vis,
            vals_vis: &mut self.vals_vis,
            vals: &mut self.vals,
        }
    }
}

impl<'a, 'ast> TypeScopeParts<'a, 'ast> {
    fn parse_src_dim(&self, dim: &'ast SrcDim) -> Dim {
        match dim {
            &SrcDim::Sized(size) => Dim::Constant(size.try_into().unwrap()),
            SrcDim::Generic(ident) => {
                let key = self.vals_vis.get(ident.name.as_str()).expect(&ident.name);
                key.as_dim().unwrap()
            }
            SrcDim::Elided => Dim::Top,
        }
    }

    pub fn parse_type_sig(&self, sig: &'ast TypeSig) -> ResolvedType {
        let TypeSig { scalar, dims } = sig;
        let scalar = *self
            .types_vis
            .get(scalar.name.as_str())
            .expect(&scalar.name);
        let dims: Vec<Dim> = dims.iter().map(|dim| self.parse_src_dim(dim)).collect();

        ResolvedType { scalar, dims }
    }

    pub fn parse_func_type<S: AsRef<str>>(&mut self, func_def: &'ast FuncDef) -> FuncType<S>
    where
        S: From<&'ast str>,
    {
        self.scoped_borrow(|mut ty_scope| {
            let generics = func_def
                .generics
                .iter()
                .map(|g| g.name.as_str())
                .collect::<Vec<_>>();

            for (idx, name) in generics.iter().enumerate() {
                ty_scope.new_parsed_type(name, Scalar::TyVar(idx.try_into().unwrap()));
            }
            let generics = generics.into_iter().map(S::from).collect();

            let named_dims = func_def
                .args
                .iter()
                .flat_map(|(_, ty)| ty.dims.iter())
                .filter_map(|dim| {
                    if let SrcDim::Generic(ident) = dim {
                        Some(ident.name.as_str())
                    } else {
                        None
                    }
                })
                .unique()
                .collect::<Vec<_>>();
            for (idx, name) in named_dims.iter().enumerate() {
                ty_scope.new_parsed_dim(name, Dim::Variable(idx.try_into().unwrap()));
            }
            let named_dims = named_dims.into_iter().map(S::from).collect();

            let args = func_def
                .args
                .iter()
                .map(|(ident, ty)| (S::from(ident.name.as_str()), ty_scope.parse_type_sig(ty)))
                .collect();

            let ret = func_def
                .ret_type
                .as_ref()
                .map(|r| ty_scope.parse_type_sig(r))
                .unwrap_or(ResolvedType::scalar(Scalar::Unit));

            FuncType {
                args,
                generics,
                named_dims,
                ret,
            }
        })
    }

    pub fn new_value(
        &mut self,
        ident: &'ast Ident,
        type_key: TypeKey,
        slot: VariableRef,
    ) -> TypeKey {
        self.vals_vis
            .insert(ident.name.as_str(), DimOrVar::Var(slot, type_key));

        type_key
    }

    pub fn new_parsed_type(&mut self, ident: &'ast str, scalar: Scalar) {
        self.types_vis.insert(ident, scalar);
    }

    pub fn new_parsed_dim(&mut self, ident: &'ast str, dim: Dim) {
        self.vals_vis.insert(ident, DimOrVar::Dim(dim));
    }

    pub fn typed_key(&mut self, ty: Type) -> TypeKey {
        self.vals.new_key(ty)
    }

    pub fn resolved_key(&mut self, ty: &ResolvedType) -> TypeKey {
        let sk = self.vals.context.scalar.new_key(ty.scalar);
        let dv = ty
            .dims
            .iter()
            .map(|&dim| self.vals.context.dim.new_key(dim))
            .collect();
        self.typed_key(Type {
            scalar: sk,
            dims: Some(dv),
        })
    }

    pub fn render(&mut self, ty: Type) -> RenderedType {
        let scalar = self.vals.context.scalar.probe_value(ty.scalar);
        let dims = ty.dims.as_ref().map(|dims| {
            dims.iter()
                .map(|&dim| self.vals.context.dim.probe_value(dim))
                .collect()
        });

        RenderedType { scalar, dims }
    }
    pub fn render_key(&mut self, key: TypeKey) -> RenderedType {
        let ty = self.vals.probe_value(key);
        self.render(ty)
    }
    pub fn render_func(&mut self, func: &FuncInstance) -> RenderedFunc {
        let args = func.args.iter().map(|tk| self.render_key(*tk)).collect();
        let ret = self.render_key(func.ret);
        RenderedFunc { args, ret }
    }

    pub fn resolve(&mut self, ty: Type) -> ResolvedType {
        let scalar = self.vals.context.scalar.probe_value(ty.scalar);
        assert_ne!(scalar, Scalar::Top);
        let dims = ty
            .dims
            .as_ref()
            .unwrap()
            .iter()
            .map(|&dim| {
                let res_dim = self.vals.context.dim.probe_value(dim);
                assert_ne!(res_dim, Dim::Top);
                res_dim
            })
            .collect();

        ResolvedType { scalar, dims }
    }
    pub fn resolve_key(&mut self, key: TypeKey) -> ResolvedType {
        let ty = self.vals.probe_value(key);
        self.resolve(ty)
    }

    pub fn scoped_borrow<F, T>(&mut self, f: F) -> T
    where
        F: FnOnce(TypeScopeParts<'_, 'ast>) -> T,
    {
        let context_snapshot = self.vals.context.snapshot();
        let type_snapshot = self.vals.snapshot();
        let mut types_vis = self.types_vis.clone();
        let mut vals_vis = self.vals_vis.clone();
        let ret_val = f(TypeScopeParts {
            types_vis: &mut types_vis,
            vals_vis: &mut vals_vis,
            vals: &mut self.vals,
        });
        self.vals.rollback_to(type_snapshot);
        self.vals.context.rollback_to(context_snapshot);

        ret_val
    }
}

#[derive(Debug)]
pub struct FuncScope<'ast, 'm> {
    pub ms: &'m ModScope<'ast>,

    pub locals: IndexVec<LocalVarKey, TypeKey>,

    pub types_vis: TypeVis<'ast>,

    pub vals_vis: ValVis<'ast>,
    pub vals: InPlaceUnificationTable<TypeKey>,
    pub ret_key: TypeKey,

    pub constraints: VecDeque<Constraint<'ast>>,
    pub calls: IndexVec<CallKey, Option<CallKind>>,
    pub contracts: IndexVec<ContractKey, CallConstraint<'ast>>,
}

impl<'ast, 'm> FuncScope<'ast, 'm> {
    pub fn new(ms: &'m ModScope<'ast>) -> Self {
        let types_vis = ms.ty_env.types_vis.clone();
        let vals_vis = ms.ty_env.vals_vis.clone();
        // TODO: this should be a snapshot / rollback instead
        let mut vals = ms.ty_env.vals.clone();
        let ret_ty = vals.context.top();
        let ret_key = vals.new_key(ret_ty);

        FuncScope {
            ms,
            ret_key,
            types_vis,
            vals_vis,
            vals,
            locals: IndexVec::new(),
            constraints: VecDeque::new(),
            contracts: IndexVec::new(),
            calls: IndexVec::new(),
        }
    }

    pub fn init_block<'f>(&'f mut self) -> BlockScope<'ast, 'm, 'f> {
        let vals_vis = self.vals_vis.clone();
        BlockScope { fs: self, vals_vis }
    }

    pub fn add_constraint(&mut self, constraint: Constraint<'ast>) {
        self.constraints.push_back(constraint);
    }
}

impl<'ast, 'm> TypeScope<'ast> for FuncScope<'ast, 'm> {
    fn as_scope<'a>(&'a mut self) -> TypeScopeParts<'a, 'ast> {
        TypeScopeParts {
            types_vis: &mut self.types_vis,
            vals_vis: &mut self.vals_vis,
            vals: &mut self.vals,
        }
    }
}

#[derive(Debug)]
pub struct BlockScope<'ast, 'm, 'f> {
    pub fs: &'f mut FuncScope<'ast, 'm>,
    vals_vis: ValVis<'ast>,
}

impl<'ast, 'm, 'f> BlockScope<'ast, 'm, 'f> {
    // pub fn resolve_val(&mut self, ident: &Ident) -> DimOrTypeKey {
    //     let ikey = self.vals_vis.get(ident.name.as_str()).unwrap();
    //     self.fs.ident_resolve.insert(ident, *ikey);
    //     self.fs.idents[ikey.0 as usize].key
    // }

    pub fn reborrow<'nb>(&'nb mut self) -> BlockScope<'ast, 'm, 'nb> {
        BlockScope {
            fs: &mut self.fs,
            vals_vis: self.vals_vis.clone(),
        }
    }
}

impl<'ast, 'm, 'f> TypeScope<'ast> for BlockScope<'ast, 'm, 'f> {
    fn as_scope<'a>(&'a mut self) -> TypeScopeParts<'a, 'ast> {
        TypeScopeParts {
            types_vis: &mut self.fs.types_vis,
            vals_vis: &mut self.vals_vis,
            vals: &mut self.fs.vals,
        }
    }
}
