//! The array record: its construction, element storage and the traits an array object carries.
// Raw-pointer field access predates `dangerous_implicit_autorefs`; the sites are reads and
// writes of `Copy` fields of a live record, and converting them to `addr_of!` is its own
// change (TOD-1202). Nothing here is a new allow: the lint did not exist when they landed.
#![allow(dangerous_implicit_autorefs)]

use super::*;
use crate::heap::element_arena::ElementRun;

mod indexed_store;

/// The entries of a layout memo, indexed by a Fibonacci hash of the 32-bit layout.
const LAYOUT_MEMO_ENTRIES: usize = 16;

impl ArrayObject {
    /// A new array of `prototype` with no properties: `new` of `Object::new(prototype)`,
    /// made with its arena storage at once.
    #[inline(always)]
    pub(crate) fn fresh(
        prototype: Value,
        elements: super::ArrayElements,
        extras: &mut ExtrasArena,
        arena: &mut ElementArena,
    ) -> Self {
        // The layout depends on the prototype alone: the last one's is kept, so a run of new
        // arrays (every literal of one realm) interns nothing.
        #[thread_local]
        static mut LAST: [(u32, u32); LAYOUT_MEMO_ENTRIES] = [(u32::MAX, 0); LAYOUT_MEMO_ENTRIES];
        let meta = Object::encode_array_proto(prototype) | OBJECT_ARRAY;
        let at = crate::fibonacci::slot32(meta, LAYOUT_MEMO_ENTRIES.trailing_zeros());
        // SAFETY: this thread's own memo; no reference to it outlives the read.
        let (key, layout) = unsafe { (*std::ptr::addr_of!(LAST))[at] };
        let object = if key == meta {
            Object {
                head: ObjectHead {
                    payload: u64::from(EMPTY_POSITION),
                    layout,
                },
            }
        } else {
            let mut object = Object::from_header(meta, 0, 0);
            object.initialize_properties(ValueVec::new(), extras, arena);
            // SAFETY: as above.
            unsafe { (*std::ptr::addr_of_mut!(LAST))[at] = (meta, object.layout) };
            object
        };
        let mut object = object;
        debug_assert!(object.proto() == prototype);
        debug_assert!(!object.has_extras() && object.payload == u64::from(EMPTY_POSITION));
        // No extras and no property store: the payload word takes the backing.
        object.payload = elements.into_raw();
        Self { object }
    }

    /// A fresh array packing `<= INLINE_PROPERTY_COUNT` narrow elements inline inside its `Object`
    /// record (`OBJECT_ARRAY | OBJECT_INLINE_STORAGE`), avoiding any `ArrayElements` allocation.
    #[inline]
    pub(crate) fn fresh_inline(
        prototype: Value,
        elements: [Value; INLINE_PROPERTY_COUNT],
        one_based: bool,
    ) -> Option<Self> {
        let payload = Object::pack_inline(elements)?;
        let meta = Object::encode_array_proto(prototype) | OBJECT_ARRAY | OBJECT_INLINE_STORAGE;
        let aux =
            crate::value_vec::INLINE_FORM | if one_based { Origin::One.aux_bits() } else { 0 };
        let object = Object::from_header(meta, aux, payload);
        Some(Self { object })
    }

    pub fn new(
        mut object: Object,
        elements: super::ArrayElements,
        extras: &mut ExtrasArena,
        arena: &mut ElementArena,
    ) -> Self {
        // Without extras before or after, the array form is a function of the object's layout
        // alone (its payload ends as the empty position): the last ones are kept.
        #[thread_local]
        static mut LAST: [(u32, u32); LAYOUT_MEMO_ENTRIES] = [(u32::MAX, 0); LAYOUT_MEMO_ENTRIES];
        let input = object.layout;
        let at = crate::fibonacci::slot32(input, LAYOUT_MEMO_ENTRIES.trailing_zeros());
        let plain = !object.has_extras();
        // SAFETY: this thread's own memo; no reference to it outlives the read.
        let (key, layout) = unsafe { (*std::ptr::addr_of!(LAST))[at] };
        if plain && key == input {
            debug_assert!(
                object
                    .inline_properties(extras)
                    .is_none_or(|values| values.iter().all(|value| value.is_undefined()))
            );
            debug_assert!(
                object.inline_properties(extras).is_some()
                    || object.payload == u64::from(EMPTY_POSITION)
            );
            object.layout = layout;
            object.payload = u64::from(EMPTY_POSITION);
            return Self::attach(object, elements, extras);
        }
        let object = Self::array_form(object, extras, arena);
        if plain && !object.has_extras() {
            debug_assert_eq!({ object.payload }, u64::from(EMPTY_POSITION));
            // SAFETY: as above.
            unsafe { (*std::ptr::addr_of_mut!(LAST))[at] = (input, object.layout) };
        }
        Self::attach(object, elements, extras)
    }

    /// `object` in the array form `new` gives it.
    pub(super) fn array_form(
        mut object: Object,
        extras: &mut ExtrasArena,
        arena: &mut ElementArena,
    ) -> Object {
        // Read as a plain object until its storage takes the array form below.
        object.set_meta(object.meta() & !OBJECT_ARRAY);
        // Array objects keep named properties in the arena; a fresh object has none inline.
        let current = object.properties(extras);
        if current.has_inline_property_storage() {
            debug_assert!(
                object
                    .inline_properties(extras)
                    .is_some_and(|values| values.iter().all(|value| value.is_undefined()))
            );
            let mut properties = ValueVec::new();
            properties.set_auxiliary(current.auxiliary());
            properties.preserve_integrity_from(current);
            object.initialize_properties(properties, extras, arena);
        }
        // An array without extras holds no property store (`set_storage_position`).
        if !object.has_extras() && object.array_store_needs_extras(object.payload as u32) {
            object.extras_mut(extras, arena);
        }
        object.set_meta(object.meta() | OBJECT_ARRAY);
        object
    }

    /// The array of `object`, an array's object in its array form (`new`), and `elements`:
    /// they go to its extras, or to its payload word where it has none.
    pub(super) fn attach(
        mut object: Object,
        elements: super::ArrayElements,
        extras: &mut ExtrasArena,
    ) -> Self {
        debug_assert!(object.is_array());
        match object.extras_mut_existing(extras) {
            Some(record) => record.elements = elements.run().raw(),
            None => {
                debug_assert!(object.payload == u64::from(EMPTY_POSITION));
                object.payload = elements.into_raw();
            }
        }
        Self { object }
    }

    #[inline]
    pub(crate) fn is_inline_elements(&self) -> bool {
        self.object.meta() & OBJECT_INLINE_STORAGE != 0
    }

    #[inline]
    pub(crate) fn inline_narrow_elements(&self) -> [u32; INLINE_PROPERTY_COUNT] {
        debug_assert!(self.is_inline_elements());
        Object::unpack_narrow(self.object.payload)
    }

    #[inline]
    pub(crate) fn is_one_based(&self, extras: &ExtrasArena, arena: &ElementArena) -> bool {
        self.object.is_one_based_array(extras, arena)
    }

    #[inline]
    pub(crate) fn origin(&self, extras: &ExtrasArena, arena: &ElementArena) -> usize {
        self.object.array_origin(extras, arena)
    }

    #[inline]
    pub(crate) fn element_len(&self, extras: &impl ExtrasRead, arena: &impl ElementRead) -> usize {
        self.object.element_len_where(true, extras, arena)
    }

    #[inline]
    pub(crate) fn element_at(
        &self,
        slot: usize,
        extras: &impl ExtrasRead,
        arena: &impl ElementRead,
    ) -> Option<Value> {
        self.object.element_at_where(true, slot, extras, arena)
    }

    #[inline]
    pub(crate) fn elements_if_backed<'a>(
        &'a self,
        extras: &'a impl ExtrasRead,
    ) -> Option<&'a super::ArrayElements> {
        (!self.is_inline_elements()).then(|| self.elements(extras))
    }

    #[inline]
    pub(crate) fn holds_only_int32_elements(&self, extras: &impl ExtrasRead, arena: &impl ElementRead) -> bool {
        if self.is_inline_elements() {
            self.inline_narrow_elements()
                .iter()
                .all(|word| word & crate::staged::value_encoding::NARROW_INTEGER_FLAG != 0)
        } else {
            self.elements(extras).holds_only_int32(arena)
        }
    }

    #[inline]
    pub(crate) fn try_store_inline(&mut self, slot: usize, value: Value) -> bool {
        self.object.try_store_inline_element(slot, value)
    }

    #[inline]
    pub(crate) fn materialize_inline_elements(&mut self, arena: &mut ElementArena) {
        self.object.materialize_inline_array_elements(arena);
    }

    #[inline(always)]
    pub fn elements<'a>(&'a self, extras: &'a impl ExtrasRead) -> &'a super::ArrayElements {
        debug_assert!(!self.is_inline_elements());
        self.object.elements_where(true, extras)
    }

    /// The elements for any change, including their backing's: the running lane's array
    /// storage proofs retire first (`retire_array_storage_proofs`).
    #[inline(always)]
    pub fn elements_mut<'a>(
        &'a mut self,
        extras: &'a mut ExtrasArena,
        arena: &mut ElementArena,
    ) -> &'a mut super::ArrayElements {
        self.announce_shrinking(extras);
        self.elements_raw_mut(extras, arena)
    }

    /// The elements for a change no proof observes (`elements_mut` announces one first).
    #[inline(always)]
    pub(super) fn elements_raw_mut<'a>(
        &'a mut self,
        extras: &'a mut ExtrasArena,
        arena: &mut ElementArena,
    ) -> &'a mut super::ArrayElements {
        self.object.elements_raw_mut_where(true, extras, arena)
    }

    /// `Object::announce_shrinking` of this array's object.
    #[inline(always)]
    pub(crate) fn announce_shrinking(&self, extras: &impl ExtrasRead) {
        self.object.announce_shrinking(extras);
    }

    /// Whether it owns nothing at all: inline elements, no extras, or the shared empty headers.
    #[inline(always)]
    pub(crate) fn owns_nothing(&self) -> bool {
        self.is_inline_elements()
            || self.object.payload == super::array_elements::empty_run_word()
            || self.object.payload == super::array_elements::empty_one_based_run_word()
    }

    /// Releases what a dead array owns, its backing's owner and its extras record, as its
    /// sweep does. Inline elements, young runs and empty headers own nothing to give up.
    pub(crate) fn release_owned(&self, extras: &mut ExtrasArena, arena: &mut ElementArena) {
        if self.is_inline_elements() {
            return;
        }
        match self.object.extras_id() {
            Some(id) => super::object_storage::release_extras_record(id, extras, arena),
            None => {
                // SAFETY: without extras, the payload word is the backing this array owns.
                let backing = unsafe { super::ArrayElements::from_raw(self.object.payload) };
                backing.release(arena);
            }
        }
    }

    /// `ArrayElements::survive_nursery`: the same values, so no proof or dependent retires.
    pub(crate) fn survive_nursery(&mut self, extras: &mut ExtrasArena, arena: &mut ElementArena) {
        if !self.is_inline_elements() {
            self.elements_raw_mut(extras, arena).survive_nursery(arena);
        }
    }

    /// `ArrayElements::widen`: the same values, so no dependent retires; a proof of the
    /// narrow backing proves no index (`ArrayStorageProofs::prove`), so none reads it.
    #[inline]
    pub(crate) fn widen_elements(&mut self, extras: &mut ExtrasArena, arena: &mut ElementArena) {
        if !self.is_inline_elements() && self.elements(extras).is_encoded(arena) {
            self.elements_raw_mut(extras, arena).widen(arena);
        }
    }

    /// `ArrayElements::narrow_in_place`: the same values, so no proof or dependent retires.
    pub(crate) fn narrow_elements(&mut self, extras: &mut ExtrasArena, arena: &mut ElementArena) -> usize {
        if self.is_inline_elements() {
            0
        } else {
            self.elements_raw_mut(extras, arena).narrow_in_place(arena)
        }
    }

    /// Replaces the present element at `index` in place where this array alone owns its
    /// backing (`ArrayElements::replace_in_place`); `false` changes nothing. A replacement
    /// changes no backing, so no array storage proof retires; a prototype's dependents do.
    #[inline(always)]
    pub(crate) fn replace_in_place(
        &mut self,
        index: usize,
        value: Value,
        extras: &mut ExtrasArena,
        arena: &mut ElementArena,
    ) -> bool {
        self.object
            .replace_element_in_place_where(true, index, value, extras, arena)
    }
}

impl ArrayObject {
    /// A copy of this array: its object (`Object::duplicate`), and its backing, which the copy
    /// takes an owner of (`ArrayElements::retain`). A copy with extras copies their record's
    /// `elements` word, so it takes the owner there.
    pub(crate) fn duplicate(&self, extras: &mut ExtrasArena, arena: &mut ElementArena) -> Self {
        let mut object = self.object.duplicate(extras);
        if self.is_inline_elements() {
            object.payload = self.object.payload;
        } else if let Some(id) = object.extras_id() {
            let shared =
                super::ArrayElements::from_record(&extras.record(id).elements).retain(arena);
            extras.record_mut(id).elements = shared.run().raw();
        } else {
            object.payload = self.elements(extras).retain(arena).into_raw();
        }
        Self { object }
    }
}

impl std::ops::Deref for ArrayObject {
    type Target = Object;
    #[inline]
    fn deref(&self) -> &Object {
        &self.object
    }
}

impl std::ops::DerefMut for ArrayObject {
    fn deref_mut(&mut self) -> &mut Object {
        &mut self.object
    }
}

impl std::fmt::Debug for ArrayObject {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // A backing held in the extras arena is not reachable from a formatter.
        let elements: Box<dyn std::fmt::Debug> = if self.is_inline_elements() {
            let unpacked = Object::unpack_inline(self.object.payload);
            Box::new(unpacked)
        } else {
            Box::new("(in the extras arena)")
        };
        formatter
            .debug_struct("ArrayObject")
            .field("object", &self.object)
            .field("elements", &*elements)
            .finish()
    }
}

impl Object {
    /// Whether this object is an array storing narrow elements inline inside `payload`.
    #[inline(always)]
    pub(crate) fn is_inline_array_elements(&self) -> bool {
        self.meta() & (OBJECT_ARRAY | OBJECT_INLINE_STORAGE)
            == (OBJECT_ARRAY | OBJECT_INLINE_STORAGE)
    }

    /// Whether this object is a 1-based array (`Origin::One`).
    #[inline(always)]
    pub(crate) fn is_one_based_array(&self, extras: &ExtrasArena, arena: &ElementArena) -> bool {
        if self.is_inline_array_elements() {
            Origin::of_aux(self.aux()) == Origin::One
        } else {
            self.is_array() && self.elements_where(true, extras).is_one_based(arena)
        }
    }

    /// Index origin of this object as an array (`1` if 1-based, else `0`).
    #[inline(always)]
    pub(crate) fn array_origin(&self, extras: &ExtrasArena, arena: &ElementArena) -> usize {
        usize::from(self.is_one_based_array(extras, arena))
    }

    #[inline]
    fn inline_element_len(&self) -> usize {
        let words = Object::unpack_narrow(self.payload);
        let deleted = Value::DELETED
            .to_narrow_reference()
            .expect("DELETED is narrow");
        (0..INLINE_PROPERTY_COUNT)
            .rfind(|&slot| words[slot] != deleted)
            .map_or(0, |last| last + 1)
    }

    /// The length of its dense element storage, safe for both backed and inline arrays.
    #[inline(always)]
    pub(crate) fn element_len_where(
        &self,
        array: bool,
        extras: &impl ExtrasRead,
        arena: &impl ElementRead,
    ) -> usize {
        if array && self.is_inline_array_elements() {
            self.inline_element_len()
        } else {
            self.elements_where(array, extras).len(arena)
        }
    }

    /// The dense element at `slot`, safe for both backed and inline arrays.
    #[inline(always)]
    pub(crate) fn element_at_where(
        &self,
        array: bool,
        slot: usize,
        extras: &impl ExtrasRead,
        arena: &impl ElementRead,
    ) -> Option<Value> {
        if array && self.is_inline_array_elements() {
            (slot < INLINE_PROPERTY_COUNT).then(|| Value::from_narrow(self.payload_narrow(slot)))
        } else {
            self.elements_where(array, extras).get(arena, slot)
        }
    }

    /// Stores `value` into inline slot `slot` when narrow-encodable and in bounds.
    #[inline]
    pub(crate) fn try_store_inline_element(&mut self, slot: usize, value: Value) -> bool {
        if !self.is_inline_array_elements() || slot >= INLINE_PROPERTY_COUNT {
            return false;
        }
        let Some(narrow) = value.to_narrow_reference() else {
            return false;
        };
        self.store_payload_narrow(slot, narrow);
        true
    }

    /// Converts an inline-elements `ArrayObject` (`OBJECT_ARRAY | OBJECT_INLINE_STORAGE`) into
    /// a heap `ArrayElements` backing before extras or property storage displace `self.payload`.
    pub(super) fn materialize_inline_array_elements(&mut self, arena: &mut ElementArena) {
        if self.meta() & (OBJECT_ARRAY | OBJECT_INLINE_STORAGE)
            != (OBJECT_ARRAY | OBJECT_INLINE_STORAGE)
        {
            return;
        }
        let values = Self::unpack_inline(self.payload);
        let one_based = Origin::of_aux(self.aux()) == Origin::One;
        let len = values
            .iter()
            .rposition(|value| !value.is_deleted())
            .map_or(0, |last| last + 1);
        let elements = if one_based {
            super::ArrayElements::from_fn_one_based(arena, len, |slot| values[slot])
        } else {
            super::ArrayElements::from_fn(arena, len, |slot| values[slot])
        };
        self.payload = elements.into_raw();
        let meta = self.meta() & !OBJECT_INLINE_STORAGE;
        let aux = self.aux() & !(crate::value_vec::INLINE_FORM | Origin::One.aux_bits());
        self.set_header(meta, aux);
    }
}

impl std::fmt::Debug for Object {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Object")
            .field("proto", &self.proto())
            .field("has_extras", &self.has_extras())
            .finish()
    }
}
