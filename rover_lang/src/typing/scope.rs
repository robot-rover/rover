use ena::unify::InPlaceUnificationTable;
use im::hashmap::Entry;
use index_vec::IndexVec;
use itertools::Itertools;
use multimap::MultiMap;

use crate::{
    TypingError, TypingResult,
    indices::{CallKey, DimVarKey, GlobalVarKey, LocalVarKey, ModuleFnKey},
    parser::ast::*,
    typing::{
        constraints::MergeConstraint,
        format::TypeRenderer,
        functions::{CallKind, FuncType, ModuleFnKind},
        types::{DimKey, ResolvedType},
        variable::PreVariableRef,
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
    pub functions: IndexVec<ModuleFnKey, (ModuleFnKind, FuncType<&'ast Ident>)>,
    pub globals: IndexVec<GlobalVarKey, ResolvedType>,
}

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

pub type TypeVis<'ast> = im::HashMap<&'ast str, Scalar>;
// TODO: maybe this shouldn't have a TypeKey, get from globals/locals instead?
pub type ValVis<'ast> = im::HashMap<&'ast str, (PreVariableRef, TypeKey)>;
pub type DimVars<'ast> = IndexVec<DimVarKey, Option<&'ast str>>;

pub struct TypeScopeParts<'a, 'ast> {
    pub types_vis: &'a mut TypeVis<'ast>,
    pub vals_vis: &'a mut ValVis<'ast>,
    pub vals: &'a mut InPlaceUnificationTable<TypeKey>,
    pub errors: &'a mut Vec<TypingError>,
    pub dims: Option<&'a mut DimVars<'ast>>,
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
            // TypeEnvironment shouldn't have any Dim::Variable dims in it
            dims: None,
        }
    }
}

impl<'a, 'ast> TypeScopeParts<'a, 'ast> {
    fn parse_src_dim(
        &mut self,
        dim: &'ast SrcDim,
        allow_out: bool,
        allow_undef: bool,
    ) -> TypingResult<DimKey> {
        match &dim.kind {
            &SrcDimKind::Sized(size) => u32::try_from(size)
                .map(|s| self.vals.context.dim.new_key(Dim::Constant(s)))
                .map_err(|_| TypingError::FixedDimTooLarge(size, dim.span.clone())),
            SrcDimKind::Generic(ident) => {
                let op = self.vals_vis.entry(ident.name.as_str());
                match op {
                    Entry::Vacant(v) if allow_undef => {
                        let ty = self
                            .vals
                            .context
                            .new_type(Scalar::Integral, Some(Vec::new()));
                        let tk = self.vals.new_key(ty);
                        let dk = self.vals.context.dim.new_key(Dim::Top);
                        v.insert((PreVariableRef::Dim(dk), tk));
                        Ok(dk)
                    }
                    Entry::Vacant(_) => Err(TypingError::UnknownIdent(ident.clone())),
                    Entry::Occupied(o) => match o.get() {
                        (PreVariableRef::Dim(dk), _) => Ok(*dk),
                        // TODO: should be able to specify dims using local integers
                        (_, _) => Err(TypingError::VariableInDimContext(ident.clone())),
                    },
                }
            }
            SrcDimKind::Elided => {
                assert!(allow_out);
                Ok(self.vals.context.dim.new_key(Dim::Top))
            }
        }
    }

    pub fn parse_type_sig(
        &mut self,
        sig: &'ast TypeSig,
        allow_out: bool,
        allow_decl: bool,
    ) -> Type {
        let scalar = self
            .types_vis
            .get(sig.scalar.name.as_str())
            .cloned()
            .ok_or_else(|| {
                self.errors
                    .push(TypingError::UnknownType(sig.scalar.clone()))
            })
            .unwrap_or(Scalar::Top);
        let scalar = self.vals.context.scalar.new_key(scalar);
        let dims = sig
            .dims
            .iter()
            .map(|dim| {
                self.parse_src_dim(dim, allow_out, allow_decl)
                    .map_err(|e| {
                        if !(allow_decl && matches!(e, TypingError::UnknownIdent(_))) {
                            self.errors.push(e)
                        }
                    })
                    .unwrap_or_else(|()| self.vals.context.dim.new_key(Dim::Top))
            })
            .collect_vec();

        Type {
            scalar,
            dims: Some(dims),
        }
    }

    pub fn parse_func_type(&mut self, func_def: &'ast FuncDef) -> FuncType<&'ast Ident> {
        self.scoped_borrow(|mut ty_scope| {
            let generics = func_def.generics.iter().collect_vec();

            for (idx, name) in generics.iter().enumerate() {
                ty_scope.new_parsed_type(&name.name, Scalar::ty_var(idx));
            }

            let named_dims = func_def
                .args
                .iter()
                .flat_map(|(_, ty)| ty.dims.iter())
                .chain(func_def.ret_type.iter().flat_map(|ty| ty.dims.iter()))
                .filter_map(|dim| {
                    if let SrcDimKind::Generic(ident) = &dim.kind {
                        Some(ident)
                    } else {
                        None
                    }
                })
                .unique_by(|ident| &ident.name)
                .collect::<IndexVec<_, _>>();
            let in_dims = named_dims.len();

            for (idx, name) in named_dims.iter_enumerated() {
                ty_scope.new_parsed_dim(&name.name, idx);
            }

            let args = func_def
                .args
                .iter()
                .map(|(ident, ty)| {
                    let ty = ty_scope.parse_type_sig(ty, false, false);
                    let rty = ty_scope.vals.render(ty);
                    (ident, rty)
                })
                .collect();

            let ret = func_def
                .ret_type
                .as_ref()
                .map(|r| ty_scope.parse_type_sig(r, true, false))
                .map(|ty| ty_scope.vals.render(ty))
                .unwrap_or(ResolvedType::unit());

            FuncType {
                args,
                generics,
                named_dims,
                in_dims,
                ret,
            }
        })
    }

    pub fn new_value(
        &mut self,
        ident: &'ast Ident,
        type_key: TypeKey,
        slot: PreVariableRef,
    ) -> TypeKey {
        self.vals_vis.insert(ident.name.as_str(), (slot, type_key));

        type_key
    }

    pub fn new_parsed_type(&mut self, ident: &'ast str, scalar: Scalar) {
        self.types_vis.insert(ident, scalar);
    }

    pub fn new_parsed_dim(&mut self, ident: &'ast str, dim: DimVarKey) {
        let ty = self.vals.context.scalar(Scalar::Integral);
        let tk = self.typed_key(ty);
        let dk = self.vals.context.dim.new_key(Dim::Variable(dim));
        self.vals_vis.insert(ident, (PreVariableRef::Dim(dk), tk));
    }

    pub fn typed_key(&mut self, ty: Type) -> TypeKey {
        self.vals.new_key(ty)
    }

    pub fn resolved_key(&mut self, ty: &ResolvedType) -> TypeKey {
        let scalar = self.vals.context.scalar.new_key(ty.scalar);
        let dims = ty.dims.as_ref().map(|vec| {
            vec.iter()
                .map(|&dim| self.vals.context.dim.new_key(dim))
                .collect()
        });
        self.typed_key(Type { scalar, dims })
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
            dims: self.dims.as_deref_mut(),
        });
        self.vals.rollback_to(type_snapshot);
        self.vals.context.rollback_to(context_snapshot);

        ret_val
    }

    pub fn new_dim_var(&mut self, name: Option<&'ast str>) -> DimVarKey {
        self.dims.as_mut().unwrap().push(name)
    }
}

#[derive(Debug)]
pub struct FuncScope<'ast, 'm> {
    pub ms: &'m ModScope<'ast>,

    pub locals: IndexVec<LocalVarKey, (TypeKey, Ident, Option<MergeConstraint<TypeKey>>)>,
    pub dims: DimVars<'ast>,

    pub types_vis: TypeVis<'ast>,

    pub vals_vis: ValVis<'ast>,
    pub vals: InPlaceUnificationTable<TypeKey>,
    pub ret_merge: MergeConstraint<TypeKey>,

    pub constraints: Vec<Constraint<'ast>>,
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
        // TODO: initing this to 0..0 and then reiniting by the caller is awkward
        let ret_merge = MergeConstraint::new(ret_key, 0..0);

        FuncScope {
            ms,
            ret_merge,
            types_vis,
            vals_vis,
            vals,
            locals: IndexVec::new(),
            dims: IndexVec::new(),
            constraints: Vec::new(),
            calls: IndexVec::new(),
            errors: Vec::new(),
        }
    }

    pub fn merge_to_constraint(&mut self) {
        for (_tk, _ident, mc_op) in &mut self.locals {
            if let Some(mc) = mc_op.take() {
                self.constraints.push(Constraint::Merge(mc))
            }
        }
        self.constraints
            .push(Constraint::Merge(self.ret_merge.clone()))
    }

    pub fn init_block<'f>(&'f mut self) -> BlockScope<'ast, 'm, 'f> {
        let vals_vis = self.vals_vis.clone();
        BlockScope { fs: self, vals_vis }
    }

    pub fn add_constraint(&mut self, constraint: Constraint<'ast>) {
        self.constraints.push(constraint);
    }
}

impl<'ast, 'm> TypeScope<'ast> for FuncScope<'ast, 'm> {
    fn as_scope<'a>(&'a mut self) -> TypeScopeParts<'a, 'ast> {
        TypeScopeParts {
            types_vis: &mut self.types_vis,
            vals_vis: &mut self.vals_vis,
            vals: &mut self.vals,
            errors: &mut self.errors,
            dims: Some(&mut self.dims),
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
            dims: Some(&mut self.fs.dims),
        }
    }
}
