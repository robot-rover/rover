use std::{collections::VecDeque, mem};

use ena::unify::{UnifyKey, UnifyValue};
use hashbrown::HashMap;

use crate::typing::types::Scalar;

use super::{
    TypeKey,
    check::{FuncScope, IndexKind},
    types::{Dim, DimKey, Type},
};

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
    },
}

impl<'ast> Constraint<'ast> {
    pub fn get_type_keys(&self) -> Vec<&TypeKey> {
        match self {
            Constraint::ArrayOf {
                elem_ty, array_ty, ..
            } => vec![elem_ty, array_ty],
            Constraint::IndexFrom {
                array_ty, ret_ty, ..
            } => vec![array_ty, ret_ty],
            Constraint::Call {
                args_ty, ret_ty, ..
            } => args_ty.iter().chain(std::iter::once(ret_ty)).collect(),
            Constraint::UnifyDims { .. } => vec![],
        }
    }

    pub fn get_type_keys_mut(&mut self) -> Vec<&mut TypeKey> {
        match self {
            Constraint::ArrayOf {
                elem_ty, array_ty, ..
            } => vec![elem_ty, array_ty],
            Constraint::IndexFrom {
                array_ty, ret_ty, ..
            } => vec![array_ty, ret_ty],
            Constraint::Call {
                args_ty, ret_ty, ..
            } => args_ty.iter_mut().chain(std::iter::once(ret_ty)).collect(),
            Constraint::UnifyDims { .. } => vec![],
        }
    }
}

fn dims_delta(indicies: &Vec<IndexKind>) -> i32 {
    indicies
        .iter()
        .map(|ik| match ik {
            IndexKind::Reduce => -1,
            IndexKind::Keep => 0,
            IndexKind::New => 1,
        })
        .sum()
}

fn check_dims(
    ty_dims: &mut Vec<DimKey>,
    expected_len: usize,
    all_dims: &mut Vec<Dim>,
) {
    assert!(
        ty_dims.len() <= expected_len,
        "Type has too many dims"
    );
    ty_dims.resize_with(expected_len, || {
        let key = all_dims.len();
        all_dims.push(Dim::Top);
        key.into()
    });
}


struct DimLockResult {
    did_lock: bool,
    changed_array: bool,
    changed_elem: bool,
}

fn maybe_lock_dims(elem: &mut Type, array: &mut Type, delta: i32, all_dims: &mut Vec<Dim>) -> DimLockResult {
    let mut changed_array = false;
    let mut changed_elem = false;

    let did_lock = match (elem.can_expand_dims, array.can_expand_dims) {
        (false, true) => {
            let expected_array_dims = elem.dims.len() as i32 + delta;
            check_dims(&mut array.dims, expected_array_dims.try_into().unwrap(), all_dims);
            changed_array = true;
            array.can_expand_dims = false;
            true
        },
        (true, false) => {
            let expected_elem_dims = array.dims.len() as i32 - delta;
            check_dims(&mut elem.dims, expected_elem_dims.try_into().unwrap(), all_dims);
            changed_elem = true;
            elem.can_expand_dims = false;
            true
        },
        (false, false) => {
            assert_eq!(elem.dims.len(), (array.dims.len() as i32 + delta) as usize);
            false
        }
        (true, true) => false,
    };

    DimLockResult { did_lock, changed_array, changed_elem }
}



struct ConstraintSystem<'ast> {
    constraints: Vec<Constraint<'ast>>,
    types: Vec<Type>,
    dims: Vec<Dim>,
}

struct ConstraintCache {
    ty_sens: HashMap<TypeKey, Vec<usize>>,
    dim_sens: HashMap<DimKey, Vec<usize>>,

    dirty: Vec<bool>,
    queue: VecDeque<usize>,
}

impl<'ast> ConstraintSystem<'ast> {
    fn new(fs: &mut FuncScope<'ast, '_>) -> Self {
        let mut constraints = mem::take(&mut fs.fds.constraints);
        let (types, dims) = Self::deembed_ena(fs, &mut constraints);
        Self {
            constraints,
            types,
            dims,
        }
    }

    fn deembed_ena(fs: &mut FuncScope, constraints: &mut Vec<Constraint>) -> (Vec<Type>, Vec<Dim>) {
        let mut types: Vec<Type> = Vec::new();
        let mut types_map: HashMap<TypeKey, TypeKey> = HashMap::new();
        let mut dims: Vec<Dim> = Vec::new();
        let mut dims_map: HashMap<DimKey, DimKey> = HashMap::new();

        for constraint in constraints {
            for key in constraint.get_type_keys_mut() {
                let root_key = fs.fds.types.find(*key);
                *key = *types_map.entry(root_key).or_insert_with(|| {
                    let new_key = TypeKey::from_index(types.len().try_into().unwrap());
                    let val = fs.fds.types.probe_value(root_key);
                    types.push(val);
                    new_key
                });
            }
        }

        for ty in &mut types {
            for key in &mut ty.dims {
                let root_key = fs.fds.types.context.find(*key);
                *key = *dims_map.entry(root_key).or_insert_with(|| {
                    let new_key = DimKey::from_index(dims.len().try_into().unwrap());
                    let val = fs.fds.types.context.probe_value(root_key);
                    dims.push(val);
                    new_key
                });
            }
        }

        (types, dims)
    }

    fn gen_cache(&self) -> ConstraintCache {
        let mut dim_sens: HashMap<DimKey, Vec<usize>> = HashMap::new();
        let mut ty_sens: HashMap<TypeKey, Vec<usize>> = HashMap::new();

        for (c_idx, constraint) in self.constraints.iter().enumerate() {
            for ty in constraint.get_type_keys() {
                ty_sens.entry(*ty).or_default().push(c_idx);
            }
            if let Constraint::UnifyDims { dims } = constraint {
                for dim in dims {
                    dim_sens.entry(*dim).or_default().push(c_idx);
                }
            }
        }

        let dirty = vec![true; self.constraints.len()];
        let queue: VecDeque<usize> = (0..self.constraints.len()).collect();

        ConstraintCache {
            ty_sens,
            dim_sens,
            dirty,
            queue,
        }
    }

    fn touch_ty(cache: &mut ConstraintCache, key: TypeKey) {
        if let Some(v) = cache.ty_sens.get(&key) {
            for c_idx in v.iter().cloned() {
                if !cache.dirty[c_idx] {
                    cache.dirty[c_idx] = true;
                    cache.queue.push_back(c_idx);
                }
            }
        }
    }

    fn unify_dims(
        constraints: &mut Vec<Constraint>,
        cache: &mut ConstraintCache,
        dims: [DimKey; 2],
    ) {
        let constraint_idx = constraints.len();
        constraints.push(Constraint::UnifyDims { dims });
        cache.dirty.push(true);
        cache.queue.push_back(constraint_idx);

        for dim in dims {
            cache.dim_sens.entry(dim).or_default().push(constraint_idx);
        }
    }

    pub fn solve_constraints(&mut self, fs: &mut FuncScope) {
        let mut cache = self.gen_cache();

        while let Some(c_idx) = cache.queue.pop_front() {
            assert!(cache.dirty[c_idx], "Constraint queued but not dirty!");
            cache.dirty[c_idx] = false;

            // TODO: Maybe remove this clone later
            match self.constraints[c_idx].clone() {
                Constraint::ArrayOf {
                    elem_ty,
                    array_ty,
                    extra_dims,
                } => {
                    // Get references to the types (type key pointees)
                    let [elem, array] = self
                        .types
                        .get_disjoint_mut::<usize, 2>([elem_ty.into(), array_ty.into()])
                        .unwrap();

                    let DimLockResult { did_lock, mut changed_array, mut changed_elem } = maybe_lock_dims(elem, array, extra_dims.try_into().unwrap(), &mut self.dims);

                    if did_lock {
                        // Now that they are fixed, unify with the element's dims
                        for i in 0..elem.dims.len() {
                            let elem_dim_key = elem.dims[i];
                            let array_dim_key = array.dims[i + extra_dims];

                            Self::unify_dims(
                                &mut self.constraints,
                                &mut cache,
                                [elem_dim_key, array_dim_key],
                            );
                        }
                    }

                    // Unify the scalar types of the types
                    let union = Scalar::unify_values(elem.scalar, array.scalar).unwrap();
                    if union != elem.scalar {
                        elem.scalar = union.clone();
                        changed_elem = true;
                    }
                    if union != array.scalar {
                        array.scalar = union;
                        changed_array = true;
                    }

                    // If either type changed, update dependents.
                    if changed_elem {
                        Self::touch_ty(&mut cache, elem_ty);
                    }
                    if changed_array {
                        Self::touch_ty(&mut cache, array_ty);
                    }
                }
                Constraint::IndexFrom {
                    array_ty,
                    ret_ty,
                    index,
                } => {
                    // Get references to the types (type key pointees)
                    let [ret, array] = self
                        .types
                        .get_disjoint_mut::<usize, 2>([ret_ty.into(), array_ty.into()])
                        .unwrap();

                    let delta = dims_delta(&index);
                    let DimLockResult { did_lock, mut changed_array, changed_elem: mut changed_ret } = maybe_lock_dims(ret, array, delta, &mut self.dims);

                    if did_lock {
                        // Now that they are fixed, unify the dims
                        let mut arr_it = array.dims.iter().cloned();
                        let mut ret_it = ret.dims.iter().cloned();

                        for index_type in index.iter() {
                            match index_type {
                                IndexKind::Reduce => { arr_it.next().unwrap(); },
                                IndexKind::New => { ret_it.next().unwrap(); },
                                IndexKind::Keep => {
                                    let a = arr_it.next().unwrap();
                                    let r = ret_it.next().unwrap();
                                    Self::unify_dims(&mut self.constraints, &mut cache, [a, r]);
                                },
                            }
                        }
                    }

                    // Unify the scalar types of the types
                    let union = Scalar::unify_values(ret.scalar, array.scalar).unwrap();
                    if union != ret.scalar {
                        ret.scalar = union.clone();
                        changed_ret = true;
                    }
                    if union != array.scalar {
                        array.scalar = union;
                        changed_array = true;
                    }
                    //
                    // If either type changed, update dependents.
                    if changed_ret {
                        Self::touch_ty(&mut cache, ret_ty);
                    }
                    if changed_array {
                        Self::touch_ty(&mut cache, array_ty);
                    }
                }
                Constraint::Call {
                    func,
                    args_ty,
                    ret_ty,
                } => {
                    // TODO: Eventually support auto-vectorize here
                    for f in fs.ms.functions.get(func) {
                    }
                }
                Constraint::UnifyDims { dims: [dim0, dim1] } => {}
            }
        }
    }
}
