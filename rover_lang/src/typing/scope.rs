use std::collections::VecDeque;

use ena::unify::InPlaceUnificationTable;
use index_vec::IndexVec;
use itertools::Itertools;
use multimap::MultiMap;

use crate::{
    TypingError, TypingResult, VariableRef,
    error::Span,
    indices::{CallKey, GlobalVarKey, LocalVarKey, ModuleFnKey},
    parser::ast::*,
    typing::{
        format::{RenderedFunc, RenderedType},
        functions::{CallKind, FuncInstance, FuncType, ModuleFnKind},
        types::ResolvedType,
    },
};

use super::{
    constraints::Constraint,
    types::{Dim, Scalar, Type, TypeKey},
};

#[derive(Debug, Default)]
pub struct ModScope<'ast> {
    pub ty_env: TypeEnvironment<'ast>,
    pub function_vis: MultiMap<&'ast str, ModuleFnKey>,
    pub functions: IndexVec<ModuleFnKey, (ModuleFnKind, FuncType<&'ast str>)>,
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
pub enum IndexDelta {
    Reduce,
    Keep,
    New,
}

impl From<&Index> for IndexDelta {
    fn from(value: &Index) -> Self {
        match &value.kind {
            IndexKind::Single(_) => IndexDelta::Reduce,
            IndexKind::Sliced(_, _) => IndexDelta::Keep,
            IndexKind::Broadcast => IndexDelta::New,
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

pub type MaybeType = Result<ResolvedType, Scalar>;

pub type TypeVis<'ast> = im::HashMap<&'ast str, Scalar>;
pub type ValVis<'ast> = im::HashMap<&'ast str, DimOrVar>;

pub struct TypeScopeParts<'a, 'ast> {
    pub types_vis: &'a mut TypeVis<'ast>,
    pub vals_vis: &'a mut ValVis<'ast>,
    pub vals: &'a mut InPlaceUnificationTable<TypeKey>,
    pub errors: &'a mut Vec<TypingError>,
}
pub trait TypeScope<'ast> {
    fn as_scope<'a>(&'a mut self) -> TypeScopeParts<'a, 'ast>;
}

#[derive(Debug, Clone, Default)]
pub struct TypeEnvironment<'ast> {
    types_vis: TypeVis<'ast>,

    vals_vis: ValVis<'ast>,
    vals: InPlaceUnificationTable<TypeKey>,

    errors: Vec<TypingError>,
}

impl<'a, 'ast> TypeScope<'ast> for TypeEnvironment<'ast> {
    fn as_scope<'b>(&'b mut self) -> TypeScopeParts<'b, 'ast> {
        TypeScopeParts {
            types_vis: &mut self.types_vis,
            vals_vis: &mut self.vals_vis,
            vals: &mut self.vals,
            errors: &mut self.errors,
        }
    }
}

impl<'a, 'ast> TypeScopeParts<'a, 'ast> {
    fn parse_src_dim(&self, dim: &'ast SrcDim) -> TypingResult<Dim> {
        match &dim.kind {
            &SrcDimKind::Sized(size) => u32::try_from(size)
                .map(|s| Dim::Constant(s))
                .map_err(|_| TypingError::FixedDimTooLarge(size, dim.span.clone())),
            SrcDimKind::Generic(ident) => self
                .vals_vis
                .get(ident.name.as_str())
                .ok_or_else(|| TypingError::UnknownIdent(ident.clone()))?
                .as_dim()
                .ok_or_else(|| TypingError::VariableInDimContext(ident.clone())),
            SrcDimKind::Elided => Ok(Dim::Top),
        }
    }

    pub fn parse_type_sig(&mut self, sig: &'ast TypeSig) -> ResolvedType {
        let scalar = self
            .types_vis
            .get(sig.scalar.name.as_str())
            .cloned()
            .ok_or_else(|| {
                self.errors
                    .push(TypingError::UnknownType(sig.scalar.clone()))
            })
            .unwrap_or(Scalar::Top);
        let dims: Vec<Dim> = sig
            .dims
            .iter()
            .map(|dim| {
                self.parse_src_dim(dim)
                    .map_err(|e| self.errors.push(e))
                    .unwrap_or(Dim::Top)
            })
            .collect();

        // Don't use the resolved type constructor as type sigs are allowed to have Top in them
        // for Elided dims
        ResolvedType { scalar, dims }
    }

    pub fn parse_func_type(&mut self, func_def: &'ast FuncDef) -> FuncType<&'ast Ident> {
        self.scoped_borrow(|mut ty_scope| {
            let generics = func_def.generics.iter().collect_vec();

            for (idx, name) in generics.iter().enumerate() {
                let scalar = Scalar::ty_var(idx, name.span.clone())
                    .map_err(|err| ty_scope.errors.push(err))
                    .unwrap_or(Scalar::Top);
                ty_scope.new_parsed_type(&name.name, scalar);
            }

            let named_dims = func_def
                .args
                .iter()
                .flat_map(|(_, ty)| ty.dims.iter())
                .filter_map(|dim| {
                    if let SrcDimKind::Generic(ident) = &dim.kind {
                        Some(ident)
                    } else {
                        None
                    }
                })
                .unique_by(|ident| &ident.name)
                .collect::<Vec<_>>();
            for (idx, name) in named_dims.iter().enumerate() {
                let dim = Dim::variable(idx, name.span.clone())
                    .map_err(|err| ty_scope.errors.push(err))
                    .unwrap_or(Dim::Top);
                ty_scope.new_parsed_dim(&name.name, dim);
            }

            let args = func_def
                .args
                .iter()
                .map(|(ident, ty)| (ident, ty_scope.parse_type_sig(ty)))
                .collect();

            let ret = func_def
                .ret_type
                .as_ref()
                .map(|r| ty_scope.parse_type_sig(r))
                .unwrap_or(ResolvedType::unit());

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

    pub fn resolve(&mut self, ty: Type) -> MaybeType {
        let scalar = self.vals.context.scalar.probe_value(ty.scalar);
        let dims = ty
            .dims
            .as_ref()
            .ok_or(scalar)?
            .iter()
            .map(|&dim| {
                let res_dim = self.vals.context.dim.probe_value(dim);
                res_dim
            })
            .collect();

        Ok(ResolvedType::new(scalar, dims))
    }
    pub fn resolve_key(&mut self, key: TypeKey) -> MaybeType {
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
            errors: &mut self.errors,
        });
        self.vals.rollback_to(type_snapshot);
        self.vals.context.rollback_to(context_snapshot);

        ret_val
    }
}

#[derive(Debug)]
pub struct FuncScope<'ast, 'm> {
    pub ms: &'m ModScope<'ast>,

    pub locals: IndexVec<LocalVarKey, (TypeKey, Ident)>,

    pub types_vis: TypeVis<'ast>,

    pub vals_vis: ValVis<'ast>,
    pub vals: InPlaceUnificationTable<TypeKey>,
    pub ret_key: TypeKey,

    pub constraints: VecDeque<Constraint<'ast>>,
    pub calls: IndexVec<CallKey, Option<CallKind<'ast>>>,

    pub errors: Vec<TypingError>,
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
            calls: IndexVec::new(),
            errors: Vec::new(),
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
            errors: &mut self.errors,
        }
    }
}

#[derive(Debug)]
pub struct BlockScope<'ast, 'm, 'f> {
    pub fs: &'f mut FuncScope<'ast, 'm>,
    vals_vis: ValVis<'ast>,
}

impl<'ast, 'm, 'f> BlockScope<'ast, 'm, 'f> {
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
            errors: &mut self.fs.errors,
        }
    }
}
