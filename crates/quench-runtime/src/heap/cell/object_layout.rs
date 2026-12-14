//! The object record's header words, prototype links and storage positions.
// Raw-pointer field access predates `dangerous_implicit_autorefs`; the sites are reads and
// writes of `Copy` fields of a live record, and converting them to `addr_of!` is its own
// change (TOD-1202). Nothing here is a new allow: the lint did not exist when they landed.
#![allow(dangerous_implicit_autorefs)]

use super::*;

thread_local! {
    /// The shapes whose objects changed layout without a change of shape (`Object::note_layout_unstable`),
    /// on this thread. A bit is only ever set: a set bit makes `Heap::slot_layout` answer `None` for a
    /// referent of that shape, which is always safe, while clearing one heap's bits on its reset would
    /// unset another heap's shape on the same thread.
    static LAYOUT_UNSTABLE: std::cell::RefCell<crate::bitset::BitSet> =
        std::cell::RefCell::default();
}

impl Object {
    /// The record's two stored words, `(payload, layout)`, as they are written. A fresh empty
    /// object's pair depends only on its prototype, so generated allocation copies it
    /// (`JsStepDispatch::empty_object_layout`).
    pub fn stored_words(&self) -> (u64, u32) {
        (self.head.payload, self.head.layout)
    }

    /// An object of header words `meta` and `auxiliary` (`layout`) and `payload`.
    #[inline(always)]
    pub(super) fn from_header(meta: u32, auxiliary: u32, payload: u64) -> Self {
        Self {
            head: ObjectHead {
                payload,
                layout: super::layouts::intern(header_word(meta, auxiliary)),
            },
        }
    }

    /// The header words as one: the auxiliary word low, which shape tests read most, and
    /// `meta` high (`header_word`).
    #[inline(always)]
    pub(super) fn header(&self) -> u64 {
        super::layouts::word(self.layout)
    }

    #[inline(always)]
    pub(super) fn meta(&self) -> u32 {
        (self.header() >> u32::BITS) as u32
    }

    #[inline(always)]
    pub(super) fn aux(&self) -> u32 {
        self.header() as u32
    }

    /// The interned layout id (`heap::layouts`): equal ids mean equal prototype links, flags,
    /// shapes and storage forms, so one compare proves what comparing each would.
    #[inline]
    pub fn layout_id(&self) -> u32 {
        self.layout
    }

    /// Sets both header words: the layout of the pair.
    #[inline(always)]
    pub(super) fn set_header(&mut self, meta: u32, auxiliary: u32) {
        let word = header_word(meta, auxiliary);
        if word != self.header() {
            self.layout = super::layouts::intern(word);
        }
    }

    #[inline(always)]
    pub(super) fn set_meta(&mut self, meta: u32) {
        let auxiliary = self.aux();
        self.set_header(meta, auxiliary);
    }

    #[inline(always)]
    pub(super) fn set_aux(&mut self, auxiliary: u32) {
        let meta = self.meta();
        self.set_header(meta, auxiliary);
    }

    #[quench_macros::test_visible]
    #[inline(always)]
    pub(crate) fn new(proto: Value) -> Self {
        // `with_property_storage` of empty inline storage, written out as `with_inline_values`
        // does: one header word, one intern.
        let object = Self::with_inline_values(proto, 0, &[]).expect("undefined is narrow");
        debug_assert!({
            let slow = std::mem::ManuallyDrop::new(Self::with_property_storage(
                proto,
                ValueVec::inline_property_storage(0),
                [Value::UNDEFINED; INLINE_PROPERTY_COUNT],
            ));
            slow.layout == object.layout && { slow.payload } == { object.payload }
        });
        object
    }

    /// A direct object, the usual prototype, is tested first: its record id and its range's
    /// base alone, before the decode of every other reference family.
    #[inline(always)]
    pub(super) fn encode_proto(proto: Value) -> u32 {
        match proto.direct_object_index() {
            Some(id) if (id as usize) < OBJECT_PROTO_WINDOW => PROTO_OBJECT_RECORD_BASE + id,
            _ => Self::encode_other_proto(proto),
        }
    }

    /// `encode_proto` of a direct array, as every realm's `Array.prototype` is.
    #[inline(always)]
    pub(super) fn encode_array_proto(proto: Value) -> u32 {
        match proto.direct_array_index() {
            Some(id) if (id as usize) < ARRAY_PROTO_WINDOW => PROTO_ARRAY_RECORD_BASE + id,
            _ => Self::encode_proto(proto),
        }
    }

    #[inline]
    pub(super) fn encode_other_proto(proto: Value) -> u32 {
        match proto.heap_reference() {
            Some(reference) => Self::encode_referenced_proto(proto, reference),
            None if proto.is_null() => PROTO_NULL,
            None => {
                debug_assert!(proto.is_undefined(), "a prototype is an object or null");
                PROTO_UNDEFINED
            }
        }
    }

    /// The link of a prototype that is a heap record: its window, or an overflow link.
    #[inline]
    fn encode_referenced_proto(proto: Value, reference: HeapReference) -> u32 {
        match reference {
            HeapReference::LegacySlot(index) => windowed(proto, 0, LEGACY_SLOT_CAPACITY, index),
            HeapReference::ObjectRecord(id) => {
                windowed(proto, PROTO_OBJECT_RECORD_BASE, OBJECT_PROTO_WINDOW, id)
            }
            HeapReference::ArrayRecord(id) => {
                windowed(proto, PROTO_ARRAY_RECORD_BASE, ARRAY_PROTO_WINDOW, id)
            }
            HeapReference::FunctionRecord(id) => {
                windowed(proto, PROTO_FUNCTION_RECORD_BASE, FUNCTION_PROTO_WINDOW, id)
            }
            HeapReference::PromiseRecord(id) => {
                windowed(proto, PROTO_PROMISE_RECORD_BASE, PROMISE_PROTO_WINDOW, id)
            }
            HeapReference::IteratorRecord(id) => {
                windowed(proto, PROTO_ITERATOR_RECORD_BASE, ITERATOR_PROTO_WINDOW, id)
            }
            HeapReference::CollectionRecord(id) => windowed(
                proto,
                PROTO_COLLECTION_RECORD_BASE,
                COLLECTION_PROTO_WINDOW,
                id,
            ),
            // A Wasm GC object is a prototype past every window: its link is an overflow link.
            HeapReference::WasmGcRecord(_) => overflow_link(proto),
            reference @ (HeapReference::SymbolRecord(_)
            | HeapReference::AwaitRecord(_)
            | HeapReference::StringRecord(_)
            | HeapReference::V128Record(_)
            | HeapReference::EnvironmentRecord(_)) => {
                object_extras::unreachable_prototype(reference)
            }
        }
    }

    /// The prototype reference as stored (`ProtoLink`), undecoded.
    #[inline(always)]
    pub fn proto_link(&self) -> ProtoLink {
        ProtoLink(self.meta() & PROTO_INDEX_BITS)
    }

    #[inline(always)]
    pub fn proto(&self) -> Value {
        self.proto_link().prototype()
    }

    /// The raw prototype write; `Mutation::set_prototype` notifies first.
    pub(in crate::heap) fn set_proto(&mut self, proto: Value) {
        self.set_meta((self.meta() & !PROTO_INDEX_BITS) | Self::encode_proto(proto));
    }

    /// A change to what this object offers its inheritors, if it has any, made before it takes
    /// effect: the watches and code on its values retire (`prototype_values::note_layout_change`),
    /// and so do the proofs and the code whose chain holds it, through its subject (`ChainCell`,
    /// `Dependencies::hold_layouts`). A prototype with no subject (a restored heap's, or a copy's)
    /// is named by no cell, so the global epoch advances for the proofs still keyed by it, and
    /// all code holding a prototype's value retires.
    #[inline(always)]
    pub(in crate::heap) fn note_prototype_layout_change(&self, extras: &impl ExtrasRead) {
        if self.was_used_as_prototype(extras) {
            self.note_watched_layout_change(extras);
        }
    }

    /// A change of this object's layout that keeps its shape (a prototype link, integrity, storage
    /// form, constant mark, extras), made once the object is published: the readers of its shape
    /// retire, as a shape departure retires them, because a reader relying on a layout
    /// (`Referent::Layout`) holds that shape's dependency. Construction notifies nothing.
    #[inline(always)]
    pub(in crate::heap) fn note_shape_layout_change(&self) {
        crate::code_dependencies::retire(crate::code_dependencies::space::SHAPE, self.shape());
        Self::note_layout_unstable(self.shape());
    }

    /// Records that objects of `shape` changed layout without changing shape, so a slot whose referent
    /// names that shape no longer names its layout (`Heap::slot_layout`). Set, never cleared (`LAYOUT_UNSTABLE`).
    pub(crate) fn note_layout_unstable(shape: u32) {
        LAYOUT_UNSTABLE.with(|set| {
            set.borrow_mut().insert_growing(shape as usize);
        });
    }

    /// Whether objects of `shape` have changed layout without a change of shape (`note_layout_unstable`).
    pub(crate) fn layout_unstable(shape: u32) -> bool {
        LAYOUT_UNSTABLE.with(|set| set.borrow().contains(shape as usize))
    }

    #[inline(never)]
    fn note_watched_layout_change(&self, extras: &impl ExtrasRead) {
        prototype_values::note_layout_change(self.exact_shape());
        if self.watched_subject(extras).is_some() {
            self.retire_watch(extras);
        } else {
            advance_prototype_layout_epoch();
        }
    }

    /// Retires the proofs that read this prototype's elements (`Heap::note_prototype_elements`).
    #[inline(always)]
    pub(crate) fn note_prototype_elements_change(&self, extras: &impl ExtrasRead) {
        if self.was_used_as_prototype(extras) {
            self.retire_watch(extras);
        }
    }

    pub(super) fn retire_watch(&self, extras: &impl ExtrasRead) {
        if let Some(rare) = self.rare(extras) {
            rare.watch.retire();
        }
    }

    /// This prototype's subject in its heap's dependency table (`Heap::mark_prototype`).
    pub(crate) fn watch_as(&mut self, extras: &mut ExtrasArena, elements: &mut ElementArena, watch: super::dependencies::Watch) {
        self.rare_mut(extras, elements).watch = watch;
    }

    #[quench_macros::test_visible]
    /// This watched prototype's subject, if a heap's dependency table gave it one.
    pub(crate) fn watched_subject(&self, extras: &impl ExtrasRead) -> Option<u32> {
        self.rare(extras).and_then(|rare| rare.watch.subject())
    }

    /// Whether this object is an array's, which keeps named properties in the arena.
    pub(crate) fn is_array(&self) -> bool {
        self.meta() & OBJECT_ARRAY != 0
    }

    /// The property storage descriptor, assembled from the header and, without inline
    /// storage, the payload.
    #[inline(always)]
    pub(crate) fn properties(&self, extras: &impl ExtrasRead) -> ValueVec {
        self.properties_in(|| self.storage_position(extras))
    }

    /// `properties` of an object without extras, whose storage position is its payload word.
    #[inline(always)]
    pub(crate) fn properties_plain(&self) -> ValueVec {
        debug_assert!(!self.has_extras());
        self.properties_in(|| self.payload_position())
    }

    #[inline(always)]
    fn properties_in(&self, position: impl FnOnce() -> u32) -> ValueVec {
        let integrity = self.meta() & VALUE_VEC_INTEGRITY_BITS;
        let (position, aux) = match self.meta() & (OBJECT_INLINE_STORAGE | OBJECT_ARRAY) {
            OBJECT_INLINE_STORAGE => (
                ValueVec::inline_property_storage(0).into_parts().0 & VALUE_VEC_START_BITS,
                self.aux(),
            ),
            bits if bits == (OBJECT_INLINE_STORAGE | OBJECT_ARRAY) => (
                EMPTY_POSITION,
                self.aux() & !(crate::value_vec::INLINE_FORM | Origin::One.aux_bits()),
            ),
            _ => (position(), self.aux()),
        };
        ValueVec::from_parts(integrity | position, aux)
    }

    /// Stores `properties`. A change from inline to other storage overwrites the payload
    /// word that held an inline value, so callers move inline values out first.
    pub(crate) fn set_properties(
        &mut self,
        properties: ValueVec,
        arena: &mut ValueArena,
        extras: &mut ExtrasArena,
        elements: &mut ElementArena,
    ) {
        arena.note_shape_transition(self.shape(), properties.auxiliary());
        self.note_shape_layout_change();
        self.initialize_properties(properties, extras, elements);
    }

    /// Construction before publication has no shape dependents.
    #[inline(always)]
    pub(super) fn initialize_properties(
        &mut self,
        properties: ValueVec,
        extras: &mut ExtrasArena,
        elements: &mut ElementArena,
    ) {
        self.materialize_inline_array_elements(elements);
        let (start, auxiliary) = properties.into_parts();
        // Exotic access is a fact of the object, not of the storage that replaces its own.
        // A storage change ends the object's constancy (`note_constant_write`): its readers
        // retire here, and the new word carries no mark.
        self.note_constant_write();
        let (meta, current) = (self.meta(), self.aux());
        let kept = crate::value_vec::EXOTIC_ACCESS;
        let auxiliary = (auxiliary & !crate::value_vec::CONSTANT_FORM) | (current & kept);
        let flags = meta & !(VALUE_VEC_INTEGRITY_BITS | OBJECT_INLINE_STORAGE);
        let position = start & VALUE_VEC_START_BITS;
        if properties.has_inline_property_storage() {
            let meta = flags | (start & VALUE_VEC_INTEGRITY_BITS) | OBJECT_INLINE_STORAGE;
            // Inline storage leaves the payload word alone, and its form is decided here.
            let extra_form = if self.has_extras() {
                crate::value_vec::EXTRAS_FORM
            } else {
                0
            };
            let form = OBJECT_INLINE_STORAGE | extra_form;
            self.set_header(meta, (auxiliary & !crate::value_vec::STORAGE_FORM) | form);
        } else {
            self.set_header(flags | (start & VALUE_VEC_INTEGRITY_BITS), auxiliary);
            self.set_storage_position(extras, position);
            if properties.is_narrow() {
                // Only a plain object's values take a narrow run: its payload is the position.
                debug_assert!(!self.has_extras() && self.meta() & OBJECT_ARRAY == 0);
                self.payload |= NARROW_RUN_TAG;
            }
            let form = self.storage_form();
            self.set_aux((self.aux() & !crate::value_vec::STORAGE_FORM) | form);
        }
    }

    /// The whole auxiliary word, its storage form (`storage_form`) included: what a lane
    /// record's own-field hint holds (`Vm::form_hint`), so that one compare proves the exact
    /// shape, no dictionary, no exotic access and where the values live. Every cache records
    /// `exact_shape`, which leaves the form out.
    #[inline(always)]
    pub(crate) fn guard_word(&self) -> u64 {
        u64::from(self.layout)
    }

    #[quench_macros::test_visible]
    /// What a lane record's own-field hint and a call memo's step hold: the record's layout id
    /// (`layout_id`), so that one compare of the record's own word, with no table load, proves
    /// its exact shape, storage form, prototype link and flags. The auxiliary word a hint names
    /// is `heap::layouts::auxiliary(hint)`.
    #[inline(always)]
    pub(crate) fn hint_shape(&self) -> u32 {
        debug_assert_eq!(
            self.aux() & crate::value_vec::STORAGE_FORM,
            self.storage_form()
        );
        self.layout
    }

    /// The storage-form bits of the auxiliary word (`value_vec::STORAGE_FORM`) the header's
    /// inline flag and the payload's extras tag decide. The word keeps them current: every
    /// change of either (`initialize_properties`, `extras_mut`) rewrites them, and the
    /// constructors that write the header words directly derive them the same way.
    /// Whether the payload word names a narrow run (`NARROW_RUN_TAG` beside its start): only
    /// a plain object's payload outside inline storage is a start; inline values, an array's
    /// backing and an extras word are other words.
    #[inline(always)]
    pub(super) fn holds_narrow_run(&self) -> bool {
        self.meta() & (OBJECT_INLINE_STORAGE | OBJECT_ARRAY) == 0
            && self.payload >> u32::BITS == NARROW_RUN_TAG >> u32::BITS
    }

    #[inline(always)]
    pub(super) fn storage_form(&self) -> u32 {
        let extras = if self.has_extras() {
            crate::value_vec::EXTRAS_FORM
        } else {
            0
        };
        let narrow = if self.holds_narrow_run() {
            crate::value_vec::NARROW_FORM
        } else {
            0
        };
        (self.meta() & OBJECT_INLINE_STORAGE) | extras | narrow
    }

    /// The storage start of an object whose values live in the arena and that has no
    /// extras: its payload word is then that start alone (`set_properties`), and its upper
    /// half is zero, which an extras word (`EXTRAS_TAG`) never is. `None` for inline storage
    /// or extras, whose start `storage_position` decodes.
    #[inline(always)]
    pub(crate) fn plain_storage_start(&self) -> Option<usize> {
        // An array's word is its backing; one with values in the arena has extras.
        let plain = self.meta() & (OBJECT_INLINE_STORAGE | OBJECT_ARRAY) == 0
            && self.payload >> u32::BITS == 0;
        debug_assert!(!plain || !self.has_extras());
        plain.then_some(self.payload as usize)
    }
    /// `hinted_plain_start` of a narrow run (`value_vec::NARROW_FORM`): the run's first word
    /// where the layout id equals `hint` (`hint_shape`), a narrow form without inline storage
    /// or extras, so slot `i` is half `i` of the run counted in `u32`s from twice that word.
    #[inline(always)]
    pub(crate) fn formed_narrow_start(&self, hint: u32) -> Option<usize> {
        use crate::value_vec::{NARROW_FORM, STORAGE_FORM};
        let narrow = self.layout == hint
            && super::layouts::auxiliary(hint) & STORAGE_FORM == NARROW_FORM
            && self.payload >> u32::BITS == NARROW_RUN_TAG >> u32::BITS;
        narrow.then_some(self.payload as u32 as usize)
    }

    /// The arena storage start of an object whose layout's form a hint proved the arena form
    /// (`staged::ic::layout_form` 0): its payload word.
    #[inline(always)]
    pub(crate) fn proved_arena_start(&self) -> usize {
        debug_assert_eq!(self.plain_arena_start(), Some(self.payload as usize));
        self.payload as usize
    }

    /// The arena storage start of an object whose auxiliary word is `shape` whole, an exact
    /// shape, which only the arena form's word equals; `None` for any other word or form.
    #[inline(always)]
    pub(crate) fn formed_plain_start(&self, hint: u32) -> Option<usize> {
        // The arena form (`STORAGE_FORM` clear) has neither inline storage nor extras, so the
        // payload is the start (`plain_arena_start`) once the whole word matches.
        let plain = hint & crate::value_vec::STORAGE_FORM == 0 && self.aux() == hint;
        debug_assert!(!plain || self.plain_arena_start() == Some(self.payload as usize));
        plain.then_some(self.payload as usize)
    }

    /// `plain_storage_start` as one compare of the payload: a start never exceeds
    /// `VALUE_VEC_START_BITS`, and an extras word always does, so without inline storage a
    /// payload at most that bound is the start itself.
    #[inline(always)]
    pub(crate) fn plain_arena_start(&self) -> Option<usize> {
        let plain = self.meta() & OBJECT_INLINE_STORAGE == 0
            && self.payload <= u64::from(VALUE_VEC_START_BITS);
        debug_assert_eq!(
            plain.then_some(self.payload as usize),
            self.plain_storage_start()
        );
        plain.then_some(self.payload as usize)
    }

    #[quench_macros::test_visible]
    pub(crate) fn plain_property_storage(&self) -> Option<PlainPropertyStorage> {
        if self.has_extras() || self.properties_plain().is_dictionary() {
            return None;
        }
        Some(
            if self.meta() & (OBJECT_INLINE_STORAGE | OBJECT_ARRAY) == OBJECT_INLINE_STORAGE {
                PlainPropertyStorage::PackedInline
            } else {
                PlainPropertyStorage::Arena
            },
        )
    }

    #[quench_macros::test_visible]
    /// The storage start of an object whose values live in the arena behind extras, as a
    /// prototype's do (its `PrototypeLookupState` lives there): the start the extras hold
    /// (`storage_position`). `None` for inline storage or no extras.
    #[inline(always)]
    pub(crate) fn extras_storage_start(&self, records: &impl ExtrasRead) -> Option<usize> {
        if self.meta() & OBJECT_INLINE_STORAGE != 0 {
            return None;
        }
        // SAFETY: an extras pointer names the extras this object owns.
        self.extras(records).map(|record| record.arena_start as usize)
    }

    /// `plain_storage_start` of an object outside dictionary storage, whose start bits are
    /// then an arena start rather than a dictionary id (`ValueVec::is_dictionary`): the
    /// fast case of a read that also serves dictionaries (`Heap::property_get_shaped`).
    #[inline(always)]
    pub(crate) fn plain_shaped_start(&self) -> Option<usize> {
        if self.aux() & crate::value_vec::DICTIONARY_STORAGE != 0 {
            return None;
        }
        self.plain_storage_start()
    }

    #[inline(always)]
    pub(super) fn storage_position(&self, records: &impl ExtrasRead) -> u32 {
        match self.extras(records) {
            Some(record) => record.arena_start,
            None => self.payload_position(),
        }
    }

    /// The storage position an object without extras keeps: its payload word, or for an
    /// array, whose word holds its backing, the empty position (`set_storage_position`).
    #[inline(always)]
    pub(super) fn payload_position(&self) -> u32 {
        if self.meta() & OBJECT_ARRAY != 0 {
            EMPTY_POSITION
        } else {
            self.payload as u32
        }
    }

    #[inline]
    pub(super) fn set_storage_position(
        &mut self,
        records: &mut ExtrasArena,
        elements: &mut ElementArena,
        position: u32,
    ) {
        if let Some(record) = self.extras_mut_existing(records) {
            record.arena_start = position;
        } else if self.meta() & OBJECT_ARRAY != 0 && self.array_store_needs_extras(position) {
            self.extras_mut(records, elements).arena_start = position;
        } else {
            self.payload = u64::from(position);
        }
    }

    /// Whether an array's property store at `position`, under its current auxiliary word,
    /// holds anything: an array keeps its payload word for its elements, so such a store,
    /// or dictionary storage, lives behind extras.
    #[inline(always)]
    pub(super) fn array_store_needs_extras(&self, position: u32) -> bool {
        position != EMPTY_POSITION || self.aux() & crate::value_vec::DICTIONARY_STORAGE != 0
    }
}
