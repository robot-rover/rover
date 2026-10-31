use core::hash::Hash;
use std::marker::PhantomData;

use index_vec::{Idx, IndexVec};
use indexmap::{IndexMap, IndexSet};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UniqueIndexVec<I: Idx, T: Hash + Eq> {
    set: IndexSet<T>,
    phantom: PhantomData<I>,
}

impl<I: Idx, T: Hash + Eq> UniqueIndexVec<I, T> {
    pub fn new() -> Self {
        UniqueIndexVec {
            set: IndexSet::new(),
            phantom: PhantomData::default(),
        }
    }

    pub fn insert(&mut self, value: T) -> I {
        let (idx, _present) = self.set.insert_full(value);
        I::from_usize(idx)
    }

    pub fn finish(self) -> IndexVec<I, T> {
        self.set.into_iter().collect()
    }

    pub fn get(&self, idx: I) -> &T {
        &self.set[idx.index()]
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UniqueIndexMap<I: Idx, K: Hash + Eq, V: Default> {
    map: IndexMap<K, V>,
    phantom: PhantomData<I>,
}

impl<I: Idx, K: Hash + Eq, V: Default> UniqueIndexMap<I, K, V> {
    pub fn new() -> Self {
        UniqueIndexMap {
            map: IndexMap::new(),
            phantom: PhantomData::default(),
        }
    }

    pub fn insert(&mut self, key: K, val: V) -> I {
        let entry = self.map.entry(key);
        let index = entry.index();
        entry.or_insert(val);
        I::from_usize(index)
    }

    pub fn finish(self) -> IndexVec<I, (K, V)> {
        self.map.into_iter().collect()
    }

    pub fn get(&self, idx: I) -> (&K, &V) {
        self.map.get_index(idx.index()).unwrap()
    }
}


// This ended up being unused, but I might need it later
// impl<I: Idx, T: Hash + Eq + Clone> UniqueIndexVec<I, T> {
//     pub fn insert_ref(&mut self, value: &T) -> I {
//         // TODO this causes 2 lookups until we get an entry_ref api
//         let idx = self
//             .set
//             .get_index_of(value)
//             .unwrap_or_else(|| self.set.insert_full(value.clone()).0);
//         I::from_usize(idx)
//     }
// }
