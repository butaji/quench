use super::wtf16::{HashedUnits, JsString};
use super::wtf16::{TextHash, Units, str_text_hash, table_hash};
use super::*;
use crate::bytecode::AtomText;
use crate::vm::static_atoms;
use crate::vm::static_atoms::PropertyName;

/// Retain the canonical hash alongside its id. Growing the table moves
/// these pairs without reading the spelling or decoding any code units.
pub(super) struct IndexedAtom {
    id: Atom,
    hash: TextHash,
}

impl IndexedAtom {
    fn bucket_hash(&self) -> u64 {
        table_hash(self.hash)
    }
}

impl AtomText<'_> {
    fn equals_str(self, text: &str) -> bool {
        match self {
            AtomText::Host(name) => name == text,
            AtomText::Js(name) => match name.units() {
                Units::Ascii(bytes) => bytes == text.as_bytes(),
                units => units.iter().eq(text.encode_utf16()),
            },
        }
    }

    fn equals_units(self, units: Units<'_>) -> bool {
        match self {
            AtomText::Host(name) => match units {
                Units::Ascii(bytes) => name.as_bytes() == bytes,
                units => name.encode_utf16().eq(units.iter()),
            },
            AtomText::Js(name) => name.units() == units,
        }
    }
}

impl Vm {
    pub(super) fn atom_hash_units(units: Units<'_>) -> TextHash {
        units.text_hash()
    }

    pub(super) fn atom_hash_str(text: &str) -> TextHash {
        str_text_hash(text)
    }

    pub fn atom_units_equal_str(&self, atom: Atom, text: &str) -> bool {
        self.atom_text(atom).equals_str(text)
    }

    pub(super) fn atom_units_equal(&self, atom: Atom, units: Units<'_>) -> bool {
        self.atom_text(atom).equals_units(units)
    }

    /// Program and snapshot prefixes have already assigned every id.
    pub(super) fn index_atom_hash(&mut self, hash: TextHash, id: Atom) {
        let entry = IndexedAtom { id, hash };
        self.atoms
            .insert_unique(entry.bucket_hash(), entry, IndexedAtom::bucket_hash);
    }

    /// The atom a host name names: a static name is its id, runtime text is interned.
    pub(crate) fn property_name_atom(&mut self, name: PropertyName<'_>) -> Atom {
        match name {
            PropertyName::Static(atom) => atom,
            PropertyName::Text(text) => self.intern_atom(text),
        }
    }

    /// The atom a host name names when one exists, interning nothing.
    pub(crate) fn lookup_property_name(&self, name: PropertyName<'_>) -> Option<Atom> {
        match name {
            PropertyName::Static(atom) => Some(atom),
            PropertyName::Text(text) => self.lookup_atom(text),
        }
    }

    pub fn intern_atom(&mut self, name: &str) -> Atom {
        HashedUnits::with_text(name, |key| self.intern_units(key))
    }

    fn intern_units(&mut self, key: HashedUnits<'_>) -> Atom {
        self.intern_spelling(key, || JsString::from_unit_run(key.units()))
    }

    /// Only a vacant entry forces an owned spelling. A JS string already
    /// owns its storage and can share it on that same path.
    fn intern_spelling(&mut self, key: HashedUnits<'_>, own: impl FnOnce() -> JsString) -> Atom {
        let hash = key.hash();
        if let Some(atom) = static_atoms::find(hash, |atom| {
            AtomText::Host(static_atoms::STATIC_NAMES[atom.index()]).equals_units(key.units())
        }) {
            return atom;
        }
        let sequence = &self.atom.sequence;
        let slot = self.atoms.entry(
            table_hash(hash),
            |entry| entry.hash == hash && sequence.text(entry.id.index()).equals_units(key.units()),
            IndexedAtom::bucket_hash,
        );
        slot.or_insert_with(|| IndexedAtom {
            id: self.atom.append_name(own()),
            hash,
        })
        .get()
        .id
    }

    /// The atom with text hash `hash` for which `matches` holds: a static name, else a dynamic one.
    pub(super) fn find_atom(&self, hash: TextHash, mut matches: impl FnMut(Atom) -> bool) -> Option<Atom> {
        static_atoms::find(hash, &mut matches).or_else(|| {
            self.atoms
                .find(table_hash(hash), |entry| entry.hash == hash && matches(entry.id))
                .map(|entry| entry.id)
        })
    }

    /// The atom for a run of code units, interned without a string when it already exists.
    pub(super) fn intern_unit_run_atom(&mut self, units: Units<'_>) -> Atom {
        self.intern_units(HashedUnits::new(units))
    }

    #[quench_macros::test_visible]
    pub(super) fn intern_js_atom(&mut self, name: &JsString) -> Atom {
        self.intern_spelling(HashedUnits::new(name.units()), || name.clone())
    }

    pub(super) fn lookup_js_atom(&self, name: &JsString) -> Option<Atom> {
        let units = name.units();
        self.find_atom(Self::atom_hash_units(units), |atom| {
            self.atom_units_equal(atom, units)
        })
    }

    /// `lookup_js_atom` of the heap string `key`, found once per string record and then
    /// read from it (`Heap::string_atom`); `None` for any other value or a name with no atom.
    #[inline]
    pub(super) fn lookup_string_atom(&self, key: Value) -> Option<Atom> {
        if let Some(atom) = self.heap.string_atom(key) {
            return Some(atom);
        }
        self.heap
            .is_string(key)
            .then(|| self.find_string_atom(key))?
    }

    /// `lookup_string_atom` of a string with no atom recorded yet, found by its text hash.
    #[inline(never)]
    fn find_string_atom(&self, key: Value) -> Option<Atom> {
        let units = self.heap.string_units(key)?;
        let hash = self.heap.string_hash(key)?;
        let atom = self.find_atom(hash, |atom| self.atom_units_equal(atom, units))?;
        self.heap.record_string_atom(key, atom);
        Some(atom)
    }

    /// The text of `atom` as it is held: a host string, or the units of an atom added later.
    pub(super) fn atom_text(&self, atom: Atom) -> AtomText<'_> {
        self.atom.sequence.text(atom.index())
    }

    #[quench_macros::test_visible]
    pub(super) fn atom_value(&self, atom: Atom) -> JsString {
        match self.atom_text(atom) {
            AtomText::Host(name) => JsString::from_text(name),
            AtomText::Js(name) => name.clone(),
        }
    }
}

/// Programs compiled at run time extend the VM's atoms in place: their prefix ids are the
/// VM's, read through the shared sequence instead of copied.
impl crate::compile::AtomPrefix for Vm {
    fn len(&self) -> usize {
        self.atom.sequence.len()
    }

    fn name(&self, atom: Atom) -> &str {
        self.atom_name(atom)
    }

    fn find(&self, name: &str) -> Option<Atom> {
        self.lookup_atom(name)
    }

    fn table(&self) -> crate::bytecode::AtomTable {
        crate::bytecode::AtomTable::shared(
            self.atom.sequence.clone(),
            crate::compile::AtomPrefix::len(self),
        )
    }

    fn specialized(&self) -> bool {
        self.specialized
    }
}

#[cfg(test)]
#[path = "atom_keys/tests.rs"]
mod tests;
