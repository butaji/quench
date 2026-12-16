use super::wtf16::{TextHash, Units, str_text_hash};
use super::*;

impl Vm {
    #[quench_macros::test_visible]
    #[cfg(any(test, feature = "test-support"))]
    pub(super) fn intern_dynamic_value(&mut self, text: JsString) -> Value {
        let hash = text.units().text_hash();
        if let Some(value) = self.atom.dynamic_string(hash)
            && self
                .heap
                .string(value)
                .is_some_and(|candidate| candidate == text)
        {
            return value;
        }
        self.atom.insert_dynamic_string(&mut self.heap, text, hash)
    }
}

impl AtomState {
    /// Interns the eight `typeof` result strings of a fresh heap, in the order of `bytecode::TYPEOF_NAMES`.
    pub(super) fn intern_typeof_names(&mut self, heap: &mut Heap) {
        self.typeof_names =
            crate::bytecode::TYPEOF_NAMES.map(|text| self.intern_dynamic_ascii(heap, text));
    }

    /// The interned string value of ASCII `text`, allocated only when no live one exists.
    fn intern_dynamic_ascii(&mut self, heap: &mut Heap, text: &str) -> Value {
        debug_assert!(text.is_ascii());
        let hash = str_text_hash(text);
        if let Some(value) = self.dynamic_string(hash)
            && heap.string(value).is_some_and(|candidate| {
                matches!(candidate.units(), Units::Ascii(bytes) if bytes == text.as_bytes())
            })
        {
            return value;
        }
        self.insert_dynamic_string(heap, JsString::from_text(text), hash)
    }

    /// The live interned string last made with text hash `hash`.
    fn dynamic_string(&self, hash: TextHash) -> Option<Value> {
        self.dynamic_strings
            .as_ref()?
            .get(&u64::from(hash))
            .copied()
    }

    /// Allocates and interns `text`, whose text hash is `hash`; the record keeps the hash
    /// unless its text is inline, whose hash is made on each use.
    fn insert_dynamic_string(&mut self, heap: &mut Heap, text: JsString, hash: TextHash) -> Value {
        let kept = !text.hashes_inline();
        let value = heap.alloc_string(text);
        if kept {
            heap.remember_string_hash(value, hash);
        }
        self.dynamic_strings
            .get_or_insert_with(|| Box::new(FxHashMap::default()))
            .insert(u64::from(hash), value);
        value
    }
}
