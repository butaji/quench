//! Realm builtin installation: atom interning.

use super::*;
use crate::bytecode::AtomSequence;
use crate::vm::static_atoms;
use crate::compile::Kept;
use crate::vm::wtf16::TextHash;

impl Vm {
    /// A fresh realm and a restored snapshot start with the same indexed
    /// prefix. Keep existing capacity on reset and hash each base name once.
    /// `base` starts with the static atoms, which need no index entry: they are found in their
    /// table. Only the names past them are indexed.
    pub(in crate::vm) fn reset_atom_index(&mut self, base: &AtomTable, extra: usize) {
        let dynamic = base.len() - static_atoms::COUNT;
        let capacity = dynamic + extra;
        self.atom.sequence = Rc::new(AtomSequence::new(base.clone()));
        self.native.forget_hidden_atoms();
        if self.atoms.capacity() < capacity {
            self.atoms = hashbrown::HashTable::with_capacity(capacity);
        } else {
            self.atoms.clear();
        }
        self.atom.array_index.clear();
        self.atom.classes.clear();
        self.atom.classes.reserve(capacity);
        self.native.intrinsics.clear();
        for id in static_atoms::COUNT..base.len() {
            let name = &base[id];
            let atom = Atom::from_raw(id as u32);
            self.atom
                .register_atom_index(super::super::object_static::array_index(name), atom);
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
            self.atom.prototype = crate::vm::static_atoms::static_atom!("prototype");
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

    /// Snapshot ids are positional. Restore their original order without a lookup.
    pub(in crate::vm) fn insert_dynamic_atom(&mut self, name: JsString, hash: TextHash) -> Atom {
        let atom = self.atom.append_name(name);
        self.index_atom_hash(hash, atom);
        atom
    }

    pub fn atom_name(&self, atom: Atom) -> &str {
        self.atom.sequence.name(atom.index())
    }
}

impl AtomState {
    pub(in crate::vm) fn append_name(&mut self, name: JsString) -> Atom {
        let _kept = Kept::begin();
        let atom = Atom::from_raw(self.sequence.len() as u32);
        self.register_atom_index(name.array_index(), atom);
        self.sequence.append(name);
        atom
    }

    /// Classify the spelling once for both directions of index lookup.
    fn register_atom_index(&mut self, index: Option<u32>, atom: Atom) {
        debug_assert_eq!(atom.index() - static_atoms::COUNT, self.classes.len());
        let class = index.map(|index| {
            self.array_index.insert_first(index, atom);
            AtomClass::array_index()
        });
        self.classes.push(std::cell::Cell::new(class));
    }
}
