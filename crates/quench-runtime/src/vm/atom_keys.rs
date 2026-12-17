use super::wtf16::JsString;
use super::wtf16::{TextHash, Units, str_text_hash, table_hash};
use super::*;
use crate::bytecode::AtomText;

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

    pub fn intern_atom(&mut self, name: &str) -> Atom {
        self.intern_spelling(
            Self::atom_hash_str(name),
            |text| text.equals_str(name),
            || JsString::from_text(name),
        )
    }

    /// Both encodings use the same vacancy proof. Only a vacant entry
    /// may force the owned spelling and extend the parallel atom columns.
    fn intern_spelling(
        &mut self,
        hash: TextHash,
        equal: impl Fn(AtomText<'_>) -> bool,
        own: impl FnOnce() -> JsString,
    ) -> Atom {
        let sequence = &self.atom.sequence;
        let slot = self.atoms.entry(
            table_hash(hash),
            |entry| entry.hash == hash && equal(sequence.text(entry.id.index())),
            IndexedAtom::bucket_hash,
        );
        slot.or_insert_with(|| IndexedAtom {
            id: self.atom.append_name(own()),
            hash,
        })
        .get()
        .id
    }

    pub(super) fn find_atom(
        &self,
        hash: TextHash,
        mut matches: impl FnMut(Atom) -> bool,
    ) -> Option<Atom> {
        self.atoms
            .find(table_hash(hash), |entry| {
                entry.hash == hash && matches(entry.id)
            })
            .map(|entry| entry.id)
    }

    /// The atom for a run of code units, interned without a string when it already exists.
    pub(super) fn intern_unit_run_atom(&mut self, units: Units<'_>) -> Atom {
        self.intern_spelling(
            units.text_hash(),
            |text| text.equals_units(units),
            || JsString::from_unit_run(units),
        )
    }

    #[quench_macros::test_visible]
    pub(super) fn intern_js_atom(&mut self, name: &JsString) -> Atom {
        let units = name.units();
        self.intern_spelling(
            units.text_hash(),
            |text| text.equals_units(units),
            || name.clone(),
        )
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
        let string = self.heap.string(key)?;
        let units = string.units();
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
mod tests {
    use crate::Engine;
    use crate::test_host::TestHost;
    use std::{cell::RefCell, rc::Rc};

    #[test]
    fn one_atom_sequence_preserves_units_across_growth_and_reset() {
        use crate::bytecode::{Atom, AtomSequence, AtomTable};

        let mut vm = super::Vm::new(TestHost::default());
        let base = AtomTable::from_rcs(&[Rc::from("λ"), Rc::from("7")]);
        vm.reset_atom_index(&base, AtomSequence::FIRST_CHUNK);
        let original = vm.atom.sequence.clone();
        let lone = super::JsString::from_units(&[0xd800]);
        let id = vm.intern_js_atom(&lone);
        let replacement = vm.intern_atom("\u{fffd}");
        assert_ne!(id, replacement);
        let capacity = vm.atoms.capacity();
        for i in 0..=capacity {
            vm.intern_atom(&format!("key{i}"));
        }
        assert!(vm.atoms.capacity() > capacity);
        assert_eq!(vm.lookup_atom("λ"), Some(Atom::from_raw(0)));
        assert_eq!(vm.lookup_js_atom(&lone), Some(id));
        assert_eq!(vm.lookup_atom("\u{fffd}"), Some(replacement));
        assert!(vm.atom_value(id).units() == lone.units());

        vm.reset_atom_index(&AtomTable::default(), 0);
        assert_eq!(vm.lookup_atom("λ"), None);
        assert_eq!(vm.lookup_js_atom(&lone), None);
        assert_eq!(vm.intern_atom("7"), Atom::from_raw(0));
        assert_eq!(original.name(1), "7");
    }

    /// Equal texts held narrow and wide (an ASCII tail sliced from wide text) are one key to an
    /// indexed Map and Set, and to an object, whatever storage made them.
    #[test]
    fn equal_texts_in_any_storage_are_one_key() {
        let source = r#"
          const tail = "a".repeat(100), wide = ("é" + tail).slice(1);
          const m = new Map(), s = new Set(), o = {};
          for (let i = 0; i < 20; i++) { m.set("x" + i, i); s.add("x" + i); }
          m.set(tail, "found"); s.add(tail); o[tail] = "prop";
          print([wide === tail, m.get(wide), s.has(wide), o[wide], m.get("ü" + tail)].join());
        "#;
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = super::Vm::new(TestHost::writing_to(output.clone()));
        vm.execute(&Engine::specialize(source, "string-keys.js").unwrap())
            .unwrap();
        assert_eq!(output.borrow().as_slice(), ["true,found,true,prop,"]);
    }

    #[test]
    fn similar_short_keys_find_their_atom_in_about_one_comparison() {
        // `d0`..`d255` differ only in late units; a weak hash shares their table control bits.
        let mut vm = super::Vm::new(crate::test_host::TestHost::default());
        let source = "var o = {}; for (var i = 0; i < 256; i++) o['d' + i] = i;";
        vm.execute(&crate::Engine::specialize(source, "keys.js").unwrap())
            .unwrap();
        let mut comparisons = 0;
        for index in 0..256 {
            let name = super::JsString::from_text(&format!("d{index}"));
            let hash = super::Vm::atom_hash_units(name.units());
            let found = vm.find_atom(hash, |atom| {
                comparisons += 1;
                vm.atom_units_equal(atom, name.units())
            });
            assert!(found.is_some(), "d{index} is interned");
        }
        assert!(
            comparisons < 256 * 5 / 4,
            "{comparisons} comparisons for 256 lookups"
        );
    }
}
