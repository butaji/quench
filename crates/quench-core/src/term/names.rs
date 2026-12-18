//! The symbol names of a store and the symbol index over them. A store's names are the base's,
//! read in place from the mapping, then those interned since, owned. The index is a flat table of
//! symbol numbers, probed by name, so a name is looked up without a copy of it. Each slot holds a
//! symbol plus one (0 is empty); the table grows at the store's load factor (`LOAD_NUM`/`LOAD_DEN`).

use std::hash::BuildHasher;

use rustc_hash::FxBuildHasher;

use super::{Base, LOAD_DEN, LOAD_NUM};
use crate::term::Sym;

/// The table's size before the first name: a power of two.
const MIN_SLOTS: usize = 64;

/// The names of a store, by symbol number.
#[derive(Clone, Copy)]
pub(super) struct Names<'a> {
    pub base: Option<&'a Base>,
    pub owned: &'a [Box<str>],
}

impl<'a> Names<'a> {
    #[must_use]
    pub fn len(self) -> usize {
        self.base.map_or(0, Base::names) + self.owned.len()
    }

    /// The name of symbol `i`.
    #[must_use]
    pub fn get(self, i: usize) -> &'a str {
        match self.base {
            Some(base) if i < base.names() => base.name(i),
            Some(base) => &self.owned[i - base.names()],
            None => &self.owned[i],
        }
    }
}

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
    /// The index of every name in `names`, where symbol `i` is `names.get(i)`.
    #[must_use]
    pub fn of(names: Names) -> Self {
        let mut index = Self::default();
        for i in 0..names.len() {
            index.insert(names, Sym(u32::try_from(i).expect("symbol overflow")));
        }
        index
    }

    /// The index over `used` names in `slots`, as written by `slots`.
    #[must_use]
    pub fn from_slots(slots: Vec<u32>, used: usize) -> Self {
        Self { slots, used }
    }

    #[must_use]
    pub fn slots(&self) -> &[u32] {
        &self.slots
    }

    /// The symbol named `name`.
    #[must_use]
    pub fn get(&self, names: Names, name: &str) -> Option<Sym> {
        let mask = self.slots.len() - 1;
        let mut at = hash(name) & mask;
        loop {
            match self.slots[at] {
                0 => return None,
                entry if names.get(entry as usize - 1) == name => return Some(Sym(entry - 1)),
                _ => at = (at + 1) & mask,
            }
        }
    }

    /// Adds symbol `s` to the index, where `names.get(s)` is its name. Symbols are added in order,
    /// so the ones before `s` are the table's entries.
    pub fn insert(&mut self, names: Names, s: Sym) {
        if (self.used + 1) * LOAD_DEN > self.slots.len() * LOAD_NUM {
            self.slots = vec![0; self.slots.len() * 2];
            self.used = 0;
            for i in 0..s.0 as usize {
                self.place(i as u32 + 1, names.get(i));
            }
        }
        self.place(s.0 + 1, names.get(s.0 as usize));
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
        let view = Names { base: None, owned: &names };
        let mut index = NameIndex::default();
        for i in 0..names.len() {
            index.insert(view, Sym(i as u32));
        }
        for (i, n) in names.iter().enumerate() {
            assert_eq!(index.get(view, n), Some(Sym(i as u32)));
        }
        assert_eq!(index.get(view, "absent"), None);
        let built = NameIndex::of(view);
        assert_eq!(built.get(view, "name-999"), Some(Sym(999)));
    }
}
