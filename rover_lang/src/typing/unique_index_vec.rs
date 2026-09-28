use core::hash::Hash;

use hashbrown::{HashMap, hash_map::Entry};
use index_vec::{Idx, IndexVec};

#[derive(Debug, Clone)]
pub struct UniqueIndexVec<I: Idx, T: Hash + Clone + Eq> {
    // TODO: how to avoid cloning T
    index_vec: IndexVec<I, T>,
    lookup: HashMap<T, I>,
}

impl<I: Idx, T: Hash + Clone + Eq> UniqueIndexVec<I, T> {
    pub fn new() -> Self {
        UniqueIndexVec {
            index_vec: IndexVec::new(),
            lookup: HashMap::new(),
        }
    }

    pub fn insert(&mut self, value: T) -> I {
        match self.lookup.entry(value) {
            Entry::Occupied(occupied) => *occupied.get(),
            Entry::Vacant(vacant) => {
                let new_key = self.index_vec.push(vacant.key().clone());
                vacant.insert(new_key);
                new_key
            }
        }
    }

    pub fn finish(self) -> IndexVec<I, T> {
        self.index_vec
    }
}
