//! The object's header words: the stored pair, the layout's words, and the constructors' header.

use super::*;

impl Object {
    /// The record's two stored words, `(payload, layout)`, as they are written. A fresh empty
    /// object's pair depends only on its prototype, so generated allocation copies it
    /// (`JsStepDispatch::empty_object_layout`).
    pub fn stored_words(&self) -> (u64, u32) {
        (self.head.payload, self.head.layout.raw())
    }

    /// An object of header words `meta` and `auxiliary` (`layout`) and `payload`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::heap::cell) fn from_header(meta: u32, auxiliary: u32, payload: u64) -> Self {
        Self {
            head: ObjectHead {
                payload,
                layout: super::super::layouts::intern(header_word(meta, auxiliary)),
            },
        }
    }

    /// The header words as one: the auxiliary word low, which shape tests read most, and
    /// `meta` high (`header_word`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::heap::cell) fn header(&self) -> u64 {
        super::super::layouts::word(self.layout)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::heap::cell) fn meta(&self) -> u32 {
        (self.header() >> u32::BITS) as u32
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::heap::cell) fn aux(&self) -> u32 {
        self.header() as u32
    }

    /// The interned layout id (`heap::layouts`): equal ids mean equal prototype links, flags,
    /// shapes and storage forms, so one compare proves what comparing each would.
    #[inline]
    pub fn layout_id(&self) -> LayoutId {
        self.layout
    }

    /// Sets both header words: the layout of the pair.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::heap::cell) fn set_header(&mut self, meta: u32, auxiliary: u32) {
        let word = header_word(meta, auxiliary);
        if word != self.header() {
            self.layout = super::super::layouts::intern(word);
        }
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::heap::cell) fn set_meta(&mut self, meta: u32) {
        let auxiliary = self.aux();
        self.set_header(meta, auxiliary);
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::heap::cell) fn set_aux(&mut self, auxiliary: u32) {
        let meta = self.meta();
        self.set_header(meta, auxiliary);
    }

    #[quench_macros::test_visible]
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn new(proto: Value) -> Self {
        // `with_property_storage` of empty inline storage, written out as `with_inline_values`
        // does: one header word, one intern.
        Self::with_inline_values(proto, quench_edge::ShapeId::from_raw(0), &[]).expect("undefined is narrow")
    }

}
