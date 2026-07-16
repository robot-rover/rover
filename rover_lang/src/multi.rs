use std::{
    borrow::Borrow,
    hash::{BuildHasher, Hash},
};

use multimap::MultiMap;

pub trait MultiMapExt<K, V>
where
    K: Eq + Hash,
{
    fn get_iter<'a, Q>(&'a self, k: &Q) -> impl Iterator<Item = &'a V>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
        V: 'a;

    fn get_iter_mut<'a, Q>(&'a mut self, k: &Q) -> impl Iterator<Item = &'a mut V>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
        V: 'a;
}

impl<K, V, S> MultiMapExt<K, V> for MultiMap<K, V, S>
where
    K: Eq + Hash,
    S: BuildHasher,
{
    fn get_iter<'a, Q>(&'a self, k: &Q) -> impl Iterator<Item = &'a V>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
        V: 'a,
    {
        self.get_vec(k).map(|v| v.iter()).into_iter().flatten()
    }

    fn get_iter_mut<'a, Q>(&'a mut self, k: &Q) -> impl Iterator<Item = &'a mut V>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
        V: 'a,
    {
        self.get_vec_mut(k)
            .map(|v| v.iter_mut())
            .into_iter()
            .flatten()
    }
}
