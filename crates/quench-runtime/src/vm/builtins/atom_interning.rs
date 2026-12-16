//! Realm builtin installation: atom interning.

use super::*;
use crate::bytecode::{AtomSequence, AtomText};

impl Vm {
    /// A fresh realm and a restored snapshot start with the same indexed
    /// prefix. Keep existing capacity on reset and hash each base name once.
    pub(in crate::vm) fn reset_atom_index(&mut self, base: &AtomTable, extra: usize) {
        let capacity = base.len() + extra;
        self.atom.sequence = Rc::new(AtomSequence::new(base.clone()));
        self.native.forget_hidden_atoms();
        if self.atoms.capacity() < capacity {
            self.atoms = hashbrown::HashTable::with_capacity(capacity);
        } else {
            self.atoms.clear();
        }
        self.atom.array_index.clear();
        self.atom.name_memo.clear();
        self.atom.classes.clear();
        self.atom.classes.reserve(capacity);
        self.native.intrinsics.clear();
        for (id, name) in base.iter().enumerate() {
            let atom = Atom::from_raw(id as u32);
            self.register_atom_index(super::super::object_static::array_index(name), atom);
            self.index_atom_hash(Self::atom_hash_str(name), atom);
        }
    }

    pub fn lookup_atom(&self, name: &str) -> Option<Atom> {
        self.find_atom(Self::atom_hash_str(name), |atom| {
            self.atom_units_equal_str(atom, name)
        })
    }

    /// The `prototype` atom, interned once per program reset instead of hashed per use.
    pub fn prototype_atom(&mut self) -> Atom {
        if self.atom.prototype == NO_CACHED_ATOM {
            self.atom.prototype = self.intern_atom("prototype");
        }
        self.atom.prototype
    }

    /// `lookup_atom("prototype")` without hashing once the atom is cached.
    pub(in crate::vm) fn known_prototype_atom(&self) -> Option<Atom> {
        if self.atom.prototype == NO_CACHED_ATOM {
            self.lookup_atom("prototype")
        } else {
            Some(self.atom.prototype)
        }
    }

    pub fn intern_atom(&mut self, name: &str) -> Atom {
        if let Some(atom) = self.atom.name_memo.candidate(name)
            && self.atom_units_equal_str(atom, name)
        {
            return atom;
        }
        let hash = Self::atom_hash_str(name);
        let atom = match self.find_atom(hash, |atom| self.atom_units_equal_str(atom, name)) {
            Some(atom) => atom,
            None => self.insert_dynamic_atom(JsString::from_text(name), hash),
        };
        self.atom.name_memo.record(name, atom);
        atom
    }

    pub(in crate::vm) fn insert_dynamic_atom(&mut self, name: JsString, hash: u64) -> Atom {
        let atom = Atom::from_raw(self.atom.sequence.len() as u32);
        self.register_atom_index(name.array_index(), atom);
        self.atom.sequence.append(name);
        self.index_atom_hash(hash, atom);
        atom
    }

    /// Classify the spelling once for both directions of index lookup.
    fn register_atom_index(&mut self, index: Option<u32>, atom: Atom) {
        debug_assert_eq!(atom.index(), self.atom.classes.len());
        let class = index.map(|index| {
            self.atom.array_index.insert_first(index, atom);
            AtomClass::array_index()
        });
        self.atom.classes.push(std::cell::Cell::new(class));
    }

    pub(super) fn index_atom_hash(&mut self, hash: u64, atom: Atom) {
        let sequence = &self.atom.sequence;
        self.atoms.insert_unique(hash, atom, |&atom| {
            match sequence.text(atom.index()) {
                AtomText::Host(name) => Self::atom_hash_str(name),
                AtomText::Js(name) => Self::atom_hash_units(name.units()),
            }
        });
    }

    pub fn atom_name(&self, atom: Atom) -> &str {
        self.atom.sequence.name(atom.index())
    }
}
