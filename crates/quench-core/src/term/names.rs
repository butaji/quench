//! The symbol index of a store: a flat table of symbol numbers, probed by name, so a name is
//! looked up without a copy of it. Each slot holds a symbol plus one (0 is empty); the table grows
//! at the store's load factor (`LOAD_NUM`/`LOAD_DEN`).

use std::hash::BuildHasher;

use rustc_hash::FxBuildHasher;

use super::{LOAD_DEN, LOAD_NUM};
use crate::term::Sym;

/// The table's size before the first name: a power of two.
const MIN_SLOTS: usize = 64;

pub(super) struct NameIndex {
    slots: Vec<u32>,
    used: usize,
}

fn hash(name: &str) -> usize {
    FxBuildHasher.hash_one(name) as usize
}

impl Default for NameIndex {
    fn default() -> Self {
        Self { slots: vec![0; MIN_SLOTS], used: 0 }
    }
}

impl NameIndex {
    /// The index of `names`, where symbol `i` is `names[i]`.
    #[must_use]
    pub fn of(names: &[Box<str>]) -> Self {
        let mut index = Self::default();
        for i in 0..names.len() {
            index.insert(names, Sym(u32::try_from(i).expect("symbol overflow")));
        }
        index
    }

    /// The symbol named `name` in `names`.
    #[must_use]
    pub fn get(&self, names: &[Box<str>], name: &str) -> Option<Sym> {
        let mask = self.slots.len() - 1;
        let mut at = hash(name) & mask;
        loop {
            match self.slots[at] {
                0 => return None,
                entry if &*names[entry as usize - 1] == name => return Some(Sym(entry - 1)),
                _ => at = (at + 1) & mask,
            }
        }
    }

    /// Adds symbol `s` to the index over `names`, where `names[s]` is its name. Symbols are added
    /// in order, so the ones before `s` are the table's entries.
    pub fn insert(&mut self, names: &[Box<str>], s: Sym) {
        if (self.used + 1) * LOAD_DEN > self.slots.len() * LOAD_NUM {
            self.slots = vec![0; self.slots.len() * 2];
            self.used = 0;
            for i in 0..s.0 as usize {
                self.place(i as u32 + 1, &names[i]);
            }
        }
        self.place(s.0 + 1, &names[s.0 as usize]);
    }

    fn place(&mut self, entry: u32, name: &str) {
        let mask = self.slots.len() - 1;
        let mut at = hash(name) & mask;
        while self.slots[at] != 0 {
            at = (at + 1) & mask;
        }
        self.slots[at] = entry;
        self.used += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_is_found_after_the_table_grows() {
        let names: Vec<Box<str>> = (0..1000).map(|i| format!("name-{i}").into()).collect();
        let mut index = NameIndex::default();
        for i in 0..names.len() {
            index.insert(&names, Sym(i as u32));
        }
        for (i, n) in names.iter().enumerate() {
            assert_eq!(index.get(&names, n), Some(Sym(i as u32)));
        }
        assert_eq!(index.get(&names, "absent"), None);
        let built = NameIndex::of(&names);
        assert_eq!(built.get(&names, "name-999"), Some(Sym(999)));
    }
}
