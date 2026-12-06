//! Realm builtin installation: atom interning.

use super::*;

impl Vm {
    pub fn lookup_atom(&self, name: &str) -> Option<Atom> {
        self.find_atom(Self::atom_hash_str(name), |atom| {
            self.atom_units_equal_str(atom, name)
        })
    }

    /// The `prototype` atom, interned once per program reset instead of hashed per use.
    pub fn prototype_atom(&mut self) -> Atom {
        if self.atom_state.prototype_atom == NO_CACHED_ATOM {
            self.atom_state.prototype_atom = self.intern_atom("prototype");
        }
        self.atom_state.prototype_atom
    }

    /// `lookup_atom("prototype")` without hashing once the atom is cached.
    pub(in crate::vm) fn known_prototype_atom(&self) -> Option<Atom> {
        if self.atom_state.prototype_atom == NO_CACHED_ATOM {
            self.lookup_atom("prototype")
        } else {
            Some(self.atom_state.prototype_atom)
        }
    }

    pub fn intern_atom(&mut self, name: &str) -> Atom {
        #[cfg(feature = "profile-memory")]
        self.atom_state
            .name_atom_memo
            .profile_query(name, |atom| self.atom_units_equal_str(atom, name));
        if let Some(atom) = self.atom_state.name_atom_memo.candidate(name)
            && self.atom_units_equal_str(atom, name)
        {
            return atom;
        }
        let hash = Self::atom_hash_str(name);
        let atom = match self.find_atom(hash, |atom| self.atom_units_equal_str(atom, name)) {
            Some(atom) => atom,
            None => self.insert_dynamic_atom(JsString::from_str(name), hash),
        };
        self.atom_state.name_atom_memo.record(name, atom);
        atom
    }

    pub(in crate::vm) fn insert_dynamic_atom(&mut self, name: JsString, hash: u64) -> Atom {
        let atom = self.atom_state.atom_sequence.len() as Atom;
        self.record_array_index_atom(name.host_string(), atom);
        self.atom_state.atom_sequence.append(name);
        self.atom_state.atom_classes.push(Default::default());
        self.index_atom_hash(hash, atom);
        self.core.profile.dynamic_atom();
        atom
    }

    /// Makes `atom`, spelled `name`, findable by its text and, for a canonical array index,
    /// by that index.
    pub(in crate::vm) fn index_atom(&mut self, hash: u64, atom: Atom, name: &str) {
        self.record_array_index_atom(name, atom);
        self.index_atom_hash(hash, atom);
    }

    pub(super) fn record_array_index_atom(&mut self, name: &str, atom: Atom) {
        if let Some(index) = super::super::object_static::array_index(name) {
            // The first atom with a text is the one text lookup finds.
            self.atom_state.array_index_atoms.insert_first(index, atom);
        }
    }

    pub(super) fn index_atom_hash(&mut self, hash: u64, atom: Atom) {
        let (text, sequence) = (&self.atom_state.atom_text, &self.atom_state.atom_sequence);
        self.atom_state.atoms.insert_unique(hash, atom, |&atom| {
            let index = atom as usize;
            if index < text.len() {
                Self::atom_hash_str(&text[index])
            } else {
                Self::atom_hash_units(sequence.appended(index - text.len()).units())
            }
        });
    }

    pub fn atom_name(&self, atom: Atom) -> &str {
        let index = atom as usize;
        if index < self.atom_state.atom_text.len() {
            &self.atom_state.atom_text[index]
        } else {
            self.dynamic_atom(index).host_string()
        }
    }
}
