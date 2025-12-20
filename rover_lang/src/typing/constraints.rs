use std::{collections::VecDeque, mem};

use ena::unify::{InPlaceUnificationTable, UnifyKey, UnifyValue};
use hashbrown::HashMap;
use multimap::MultiMap;

use crate::{MultiMapExt, typing::{check::FuncDefScope, types::Scalar}};

use super::{
    check::{FuncDefScopeFrozen, FuncScope, IndexKind}, types::{Dim, DimKey, Type}, TypeKey
};

#[derive(Clone, Debug)]
pub enum Constraint<'ast> {
    ArrayOf {
        elem_ty: TypeKey,
        array_ty: TypeKey,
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
    // UnifyDims {
    //     dims: [DimKey; 2],
    // },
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
            // Constraint::UnifyDims { .. } => vec![],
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
            // Constraint::UnifyDims { .. } => vec![],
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

// fn check_dims(
//     ty_dims: &mut Vec<DimKey>,
//     expected_len: usize,
// ) {
//     assert!(
//         ty_dims.len() <= expected_len,
//         "Type has too many dims"
//     );
//     ty_dims.resize_with(expected_len, || {
//         let key = all_dims.len();
//         all_dims.push(Dim::Top);
//         key.into()
//     });
// }
//

// #[derive(Default)]
// struct DimLockResult {
//     elem_add_and_lock: Option<u8>,
//     array_add_and_lock: Option<u8>,
// }

fn try_lock_dims(types: &mut InPlaceUnificationTable<TypeKey>, elem: TypeKey, array: TypeKey, delta: i32) -> bool {
    let [elem_ty, array_ty] = types.probe_many_ref([elem, array]);

    match (elem_ty.dims, array_ty.dims) {
        (Some(_), Some(_)) => true,
        (Some(elem_dims), None) => {
            let expected_array_dims = (elem_dims.len() as i32 + delta).try_into().unwrap();
            types.union_value(array, Type::array(expected_array_dims, &mut types.context));
            true
        },
        (None, Some(array_dims)) => todo!(),
        (None, None) => false,
    }
}

//     match (elem.can_expand_dims, array.can_expand_dims) {
//         (false, true) => {
//             let expected_array_dims = (elem.dims.len() as i32 + delta).try_into().unwrap();
//             assert!(array.dims.len() <= expected_array_dims);
//             ret_val.array_add_and_lock = Some((expected_array_dims - array.dims.len()).try_into().unwrap());
//         },
//         (true, false) => {
//             let expected_elem_dims = (array.dims.len() as i32 - delta).try_into().unwrap();
//             assert!(elem.dims.len() <= expected_elem_dims);
//             ret_val.elem_add_and_lock = Some((expected_elem_dims - elem.dims.len()).try_into().unwrap());
//         },
//         (false, false) => {
//             assert_eq!(elem.dims.len(), (array.dims.len() as i32 + delta) as usize);
//         }
//         (true, true) => {},
//     }
//
//     ret_val
// }

// struct ConstraintCache {
//     ty_sens: MultiMap<TypeKey, usize>,
//     dim_sens: MultiMap<DimKey, usize>,
//
//     dirty: Vec<bool>,
//     queue: VecDeque<usize>,
// }
//
// impl ConstraintCache {
//     fn new(fds: &FuncDefScope) -> Self {
//         let mut ty_sens: MultiMap<TypeKey, usize> = MultiMap::new();
//         // TODO: seems that we would need a map of dims to the types that they are in
//         // to implement dim sensitivity
//
//         for (c_idx, constraint) in fds.constraints.iter().enumerate() {
//             for ty in constraint.get_type_keys() {
//                 ty_sens.insert(*ty, c_idx);
//             }
//         }
//
//         let dirty = vec![true; fds.constraints.len()];
//         let queue: VecDeque<usize> = (0..fds.constraints.len()).collect();
//
//         ConstraintCache {
//             ty_sens,
//             // dim_sens,
//             dirty,
//             queue,
//         }
//     }
//
//     fn touch_ty(&mut self, key: TypeKey) {
//         for c_idx in self.ty_sens.get_iter(&key).cloned() {
//             if !self.dirty[c_idx] {
//                 self.dirty[c_idx] = true;
//                 self.queue.push_back(c_idx);
//             }
//         }
//     }

    // fn touch_dim(&mut self, key: DimKey) {
    //     for c_idx in self.dim_sens.get_iter(&key).cloned() {
    //         if !self.dirty[c_idx] {
    //             self.dirty[c_idx] = true;
    //             self.queue.push_back(c_idx);
    //         }
    //     }
    // }


    // fn unify_dims(
    //     &mut self,
    //     constraints: &mut Vec<Constraint>,
    //     dims: [DimKey; 2],
    // ) {
    //     let constraint_idx = constraints.len();
    //     constraints.push(Constraint::UnifyDims { dims });
    //     self.dirty.push(true);
    //     self.queue.push_back(constraint_idx);
    //
    //     for dim in dims {
    //         self.dim_sens.insert(dim, constraint_idx);
    //     }
    // }

    // TODO: this is pretty inefficient. Ideally the constraint sensitivity
    // would be propagated with the type in the unification table.
    // For now I'm just looping over all the constrains until it converges.
    pub fn solve_constraints(fs: &mut FuncScope) {
        // let (mut fds, ty_map, d_map) = fs.fds.freeze();
        // let mut cache = Self::new(&fs.fds);
        let fds = &mut fs.fds;

        loop {
            let mut dirty = false;
            for c_idx in 0..fds.constraints.len() {

                // TODO: Maybe remove this clone later
                match fds.constraints[c_idx].clone() {
                    Constraint::ArrayOf {
                        elem_ty,
                        array_ty,
                    } => {
                        // Get references to the types (type key pointees)
                        let is_locked = try_lock_dims(&mut fds.types, elem_ty, array_ty, 1);

                        if is_locked {
                            let [elem, array] = fds.types.probe_many_ref([elem_ty, array_ty]);
                            // Now that they are fixed, unify with the element's dims
                            let elem_dims = elem.dims.unwrap();
                            let arr_dims = array.dims.unwrap();
                            for i in 0..elem_dims.len() {
                                let elem_dim_key = elem_dims[i];
                                let array_dim_key = arr_dims[i + 1];

                                fds.types.context.unify_var_var(
                                    elem_dim_key,
                                    array_dim_key,
                                ).unwrap();
                            }
                        }

                        let [elem, array] = fds.types.probe_many_ref([elem_ty, array_ty]);
                        // Unify the scalar types of the types
                        let union = Scalar::unify_values(elem.scalar, array.scalar).unwrap();
                        if union != elem.scalar {
                            elem.scalar = union.clone();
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
                        let [ret, array] = fds
                            .types
                            .get_disjoint_mut::<usize, 2>([ret_ty.into(), array_ty.into()])
                            .unwrap();

                        let delta = dims_delta(&index);
                        let DimLockResult { did_lock, mut changed_array, changed_elem: mut changed_ret } = maybe_lock_dims(ret, array, delta, &mut fds.dims);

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
                                        cache.unify_dims(&mut fds.constraints, [a, r]);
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
                        for f in fs.ms.functions.get_iter(func) {
                            if f.args.len() != args_ty.len() {
                                continue;
                            }

                            for (&ck, &fk) in args_ty.iter().zip(&f.args) {
                                let ct = &fds.types[usize::from(ck)];
                            }
                        }
                    }
                    // Constraint::UnifyDims { dims: [key0, key1] } => {
                    //     let [dim0, dim1] = fds
                    //         .dims
                    //         .get_disjoint_mut::<usize, 2>([key0.into(), key1.into()])
                    //         .unwrap();
                    //
                    //     let union = Dim::unify_values(dim0, dim1, &mut ()).unwrap();
                    //     if &union != dim0 {
                    //         *dim0 = union.clone();
                    //         Self::touch_dim(&mut cache, key0);
                    //     }
                    //     if &union != dim1 {
                    //         *dim1 = union;
                    //         Self::touch_dim(&mut cache, key1);
                    //     }
                    // }
                }
            }
            if !dirty {
                break;
            }
    }
}
