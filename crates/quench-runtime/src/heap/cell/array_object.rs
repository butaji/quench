//! The array record: its construction, element storage and the traits an array object carries.
// Raw-pointer field access predates `dangerous_implicit_autorefs`; the sites are reads and
// writes of `Copy` fields of a live record, and converting them to `addr_of!` is its own
// change (TOD-1202). Nothing here is a new allow: the lint did not exist when they landed.
#![allow(dangerous_implicit_autorefs)]

use super::*;

/// The memo of a layout is indexed by a Fibonacci hash of the 32-bit layout, into 16 entries.
const LAYOUT_MEMO_MULTIPLIER: u32 = 0x9e37_79b9;
const LAYOUT_MEMO_SHIFT: u32 = 28;

impl ArrayObject {
    /// A new array of `prototype` with no properties: `new` of `Object::new(prototype)`,
    /// made with its arena storage at once.
    #[inline(always)]
    pub(crate) fn fresh(prototype: Value, elements: super::ArrayElements) -> Self {
        // The layout depends on the prototype alone: the last one's is kept, so a run of new
        // arrays (every literal of one realm) interns nothing.
        #[thread_local]
        static mut LAST: [(u32, u32); 16] = [(u32::MAX, 0); 16];
        let meta = Object::encode_array_proto(prototype) | OBJECT_ARRAY;
        let at = (meta.wrapping_mul(LAYOUT_MEMO_MULTIPLIER) >> LAYOUT_MEMO_SHIFT) as usize;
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
            object.initialize_properties(ValueVec::new());
            // SAFETY: as above.
            unsafe { (*std::ptr::addr_of_mut!(LAST))[at] = (meta, object.layout) };
            object
        };
        let mut object = object;
        debug_assert!(object.proto() == prototype);
        debug_assert!(
            object.extras_pointer().is_none() && object.payload == u64::from(EMPTY_POSITION)
        );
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
        let aux = crate::value_vec::INLINE_FORM | if one_based { DENSE_ORIGIN_ONE } else { 0 };
        let object = Object::from_header(meta, aux, payload);
        Some(Self { object })
    }

    pub fn new(mut object: Object, elements: impl Into<super::ArrayElements>) -> Self {
        let elements = elements.into();
        // Without extras before or after, the array form is a function of the object's layout
        // alone (its payload ends as the empty position): the last ones are kept.
        #[thread_local]
        static mut LAST: [(u32, u32); 16] = [(u32::MAX, 0); 16];
        let input = object.layout;
        let at = (input.wrapping_mul(LAYOUT_MEMO_MULTIPLIER) >> LAYOUT_MEMO_SHIFT) as usize;
        let plain = object.extras_pointer().is_none();
        // SAFETY: this thread's own memo; no reference to it outlives the read.
        let (key, layout) = unsafe { (*std::ptr::addr_of!(LAST))[at] };
        if plain && key == input {
            debug_assert!(
                object
                    .inline_properties()
                    .is_none_or(|values| values.iter().all(|value| value.is_undefined()))
            );
            debug_assert!(
                object.inline_properties().is_some() || object.payload == u64::from(EMPTY_POSITION)
            );
            object.layout = layout;
            object.payload = u64::from(EMPTY_POSITION);
            return Self::attach(object, elements);
        }
        let object = Self::array_form(object);
        if plain && object.extras_pointer().is_none() {
            debug_assert_eq!({ object.payload }, u64::from(EMPTY_POSITION));
            // SAFETY: as above.
            unsafe { (*std::ptr::addr_of_mut!(LAST))[at] = (input, object.layout) };
        }
        Self::attach(object, elements)
    }

    /// `object` in the array form `new` gives it.
    pub(super) fn array_form(mut object: Object) -> Object {
        // Read as a plain object until its storage takes the array form below.
        object.set_meta(object.meta() & !OBJECT_ARRAY);
        // Array objects keep named properties in the arena; a fresh object has none inline.
        let current = object.properties();
        if current.has_inline_property_storage() {
            debug_assert!(
                object
                    .inline_properties()
                    .is_some_and(|values| values.iter().all(|value| value.is_undefined()))
            );
            let mut properties = ValueVec::new();
            properties.set_auxiliary(current.auxiliary());
            properties.preserve_integrity_from(current);
            object.initialize_properties(properties);
        }
        // An array without extras holds no property store (`set_storage_position`).
        if object.extras_pointer().is_none()
            && object.array_store_needs_extras(object.payload as u32)
        {
            object.extras_mut();
        }
        object.set_meta(object.meta() | OBJECT_ARRAY);
        object
    }

    /// The array of `object`, an array's object in its array form (`new`), and `elements`:
    /// they go to its extras, or to its payload word where it has none.
    pub(super) fn attach(mut object: Object, elements: super::ArrayElements) -> Self {
        debug_assert!(object.is_array());
        match object.extras_mut_existing() {
            Some(extras) => extras.elements = elements,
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
    pub(crate) fn is_one_based(&self) -> bool {
        self.object.is_one_based_array()
    }

    #[inline]
    pub(crate) fn origin(&self) -> usize {
        self.object.array_origin()
    }

    #[inline]
    pub(crate) fn element_len(&self) -> usize {
        self.object.element_len_where(true)
    }

    #[inline]
    pub(crate) fn element_at(&self, slot: usize) -> Option<Value> {
        self.object.element_at_where(true, slot)
    }

    #[inline]
    pub(crate) fn elements_if_backed(&self) -> Option<&super::ArrayElements> {
        (!self.is_inline_elements()).then(|| self.elements())
    }

    #[inline]
    pub(crate) fn holds_only_int32_elements(&self) -> bool {
        if self.is_inline_elements() {
            self.inline_narrow_elements()
                .iter()
                .all(|word| word & crate::staged::value_encoding::NARROW_INTEGER_FLAG != 0)
        } else {
            self.elements().holds_only_int32()
        }
    }

    #[inline]
    pub(crate) fn try_store_inline(&mut self, slot: usize, value: Value) -> bool {
        self.object.try_store_inline_element(slot, value)
    }

    #[inline]
    pub(crate) fn materialize_inline_elements(&mut self) {
        self.object.materialize_inline_array_elements();
    }

    #[inline(always)]
    pub fn elements(&self) -> &super::ArrayElements {
        debug_assert!(!self.is_inline_elements());
        self.object.elements_where(true)
    }

    /// The elements for any change, including their backing's: the running lane's array
    /// storage proofs retire first (`retire_array_storage_proofs`).
    #[inline(always)]
    pub fn elements_mut(&mut self) -> &mut super::ArrayElements {
        self.announce_shrinking();
        self.elements_raw_mut()
    }

    /// The elements for a change no proof observes (`elements_mut` announces one first).
    #[inline(always)]
    pub(super) fn elements_raw_mut(&mut self) -> &mut super::ArrayElements {
        self.object.elements_raw_mut_where(true)
    }

    /// `Object::announce_shrinking` of this array's object.
    #[inline(always)]
    pub(crate) fn announce_shrinking(&self) {
        self.object.announce_shrinking();
    }

    /// Whether it owns nothing at all: inline elements, no extras, or the shared empty headers.
    #[inline(always)]
    pub(crate) fn owns_nothing(&self) -> bool {
        self.is_inline_elements()
            || self.object.payload == super::array_elements::empty_header_word()
            || self.object.payload == super::array_elements::empty_one_based_header_word()
    }

    /// Whether a dead array owns anything its drop frees: extras, or an element allocation
    /// it counts among its backing's owners. Inline elements, young runs and empty headers need none.
    #[inline]
    pub(crate) fn needs_drop(&self) -> bool {
        !self.is_inline_elements()
            && (self.object.extras_pointer().is_some() || self.elements().owner_count() != 0)
    }

    /// Copies a young run of elements to an allocation of the array's own
    /// (`ArrayElements::leave_nursery`): the same values, so no proof or dependent retires.
    pub(crate) fn leave_nursery(&mut self) {
        if !self.is_inline_elements() {
            self.elements_raw_mut().leave_nursery();
        }
    }

    /// `ArrayElements::survive_nursery`: the same values, so no proof or dependent retires.
    pub(crate) fn survive_nursery(&mut self) {
        if !self.is_inline_elements() {
            self.elements_raw_mut().survive_nursery();
        }
    }

    /// `ArrayElements::widen`: the same values, so no dependent retires; a proof of the
    /// narrow backing proves no index (`ArrayStorageProofs::prove`), so none reads it.
    #[inline]
    pub(crate) fn widen_elements(&mut self) {
        if !self.is_inline_elements() && self.elements().is_encoded() {
            self.elements_raw_mut().widen();
        }
    }

    /// `ArrayElements::narrow_in_place`: the same values, so no proof or dependent retires.
    pub(crate) fn narrow_elements(&mut self) -> usize {
        if self.is_inline_elements() {
            0
        } else {
            self.elements_raw_mut().narrow_in_place()
        }
    }

    /// Replaces the present element at `index` in place where this array alone owns its
    /// backing (`ArrayElements::replace_in_place`); `false` changes nothing. A replacement
    /// changes no backing, so no array storage proof retires; a prototype's dependents do.
    #[inline(always)]
    pub(crate) fn replace_in_place(&mut self, index: usize, value: Value) -> bool {
        self.object
            .replace_element_in_place_where(true, index, value)
    }

    /// The first value of the backing this array alone owns, which an array storage proof
    /// replaces elements through (`ArrayStorageProofs::replace`); `None` where it is shared.
    #[inline(always)]
    pub(crate) fn unique_values(&mut self) -> Option<std::ptr::NonNull<Value>> {
        if self.is_inline_elements() {
            return None;
        }
        self.elements_raw_mut().unique_values()
    }
}

impl Clone for ArrayObject {
    fn clone(&self) -> Self {
        let mut object = self.object.clone();
        if self.is_inline_elements() {
            object.payload = self.object.payload;
        } else if object.extras_pointer().is_none() {
            object.payload = self.elements().clone().into_raw();
        }
        Self { object }
    }
}

impl Drop for ArrayObject {
    fn drop(&mut self) {
        if self.is_inline_elements() {
            return;
        }
        // Extras drop their backing with the object; without them, the payload word owns it.
        if self.object.extras_pointer().is_none() {
            // SAFETY: the payload word is the backing this array owns, taken once here.
            drop(unsafe { super::ArrayElements::from_raw(self.object.payload) });
            self.object.payload = u64::from(EMPTY_POSITION);
        }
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
        let elements: Box<dyn std::fmt::Debug> = if self.is_inline_elements() {
            let unpacked = Object::unpack_inline(self.object.payload);
            Box::new(unpacked)
        } else {
            Box::new(self.elements().clone())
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

    /// Whether this object is a 1-based array (`ORIGIN_ONE_LEN` / `DENSE_ORIGIN_ONE`).
    #[inline(always)]
    pub(crate) fn is_one_based_array(&self) -> bool {
        if self.is_inline_array_elements() {
            self.aux() & DENSE_ORIGIN_ONE != 0
        } else {
            self.is_array() && self.elements_where(true).is_one_based()
        }
    }

    /// Index origin of this object as an array (`1` if 1-based, else `0`).
    #[inline(always)]
    pub(crate) fn array_origin(&self) -> usize {
        usize::from(self.is_one_based_array())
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
    pub(crate) fn element_len_where(&self, array: bool) -> usize {
        if array && self.is_inline_array_elements() {
            self.inline_element_len()
        } else {
            self.elements_where(array).len()
        }
    }

    /// The dense element at `slot`, safe for both backed and inline arrays.
    #[inline(always)]
    pub(crate) fn element_at_where(&self, array: bool, slot: usize) -> Option<Value> {
        if array && self.is_inline_array_elements() {
            (slot < INLINE_PROPERTY_COUNT).then(|| Value::from_narrow(self.payload_narrow(slot)))
        } else {
            self.elements_where(array).get(slot)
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
    pub(super) fn materialize_inline_array_elements(&mut self) {
        if self.meta() & (OBJECT_ARRAY | OBJECT_INLINE_STORAGE)
            != (OBJECT_ARRAY | OBJECT_INLINE_STORAGE)
        {
            return;
        }
        let values = Self::unpack_inline(self.payload);
        let one_based = self.aux() & DENSE_ORIGIN_ONE != 0;
        let len = values
            .iter()
            .rposition(|value| !value.is_deleted())
            .map_or(0, |last| last + 1);
        let elements = if one_based {
            super::ArrayElements::from_fn_one_based(len, |slot| values[slot])
        } else {
            super::ArrayElements::from_fn(len, |slot| values[slot])
        };
        self.payload = elements.into_raw();
        let meta = self.meta() & !OBJECT_INLINE_STORAGE;
        let aux = self.aux() & !(crate::value_vec::INLINE_FORM | DENSE_ORIGIN_ONE);
        self.set_header(meta, aux);
    }
}

impl std::fmt::Debug for Object {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Object")
            .field("proto", &self.proto())
            .field("properties", &self.properties())
            .field("inline_properties", &self.inline_values())
            .field("extras", &self.extras())
            .finish()
    }
}

impl Object {
    /// Where an object keeps its indexed store, the one home of its index keys whatever its
    /// kind: an array without extras in its payload word, any other object in its extras,
    /// and an object without extras that is no array has none yet (the shared empty backing).
    /// `array` is `is_array()`, a constant where the caller's type knows it (`ArrayObject`).
    #[inline(always)]
    pub(crate) fn elements_where(&self, array: bool) -> &super::ArrayElements {
        debug_assert!(!(array && self.is_inline_array_elements()));
        match self.extras() {
            Some(extras) => &extras.elements,
            // SAFETY: without extras, an array's payload word is the backing it owns.
            None if array => unsafe {
                super::ArrayElements::from_raw_ref(std::ptr::addr_of!(self.payload))
            },
            None => super::ArrayElements::empty_ref(),
        }
    }

    /// `elements_where` for a change: an object that is no array takes extras first, which
    /// then own its backing.
    #[inline(always)]
    pub(crate) fn elements_raw_mut_where(&mut self, array: bool) -> &mut super::ArrayElements {
        if !array {
            return &mut self.extras_mut().head.elements;
        }
        if self.is_inline_array_elements() {
            self.materialize_inline_array_elements();
        }
        match self.extras_pointer() {
            // SAFETY: owned by this object, and `&mut self` makes the borrow unique.
            Some(extras) => unsafe { &mut (*extras).head.elements },
            // SAFETY: as in `elements_where`, with `&mut self` making the borrow unique.
            None => unsafe {
                super::ArrayElements::from_raw_mut(std::ptr::addr_of_mut!(self.payload))
            },
        }
    }

    /// The indexed store of any object (`elements_where`).
    #[inline(always)]
    pub fn elements(&self) -> &super::ArrayElements {
        self.elements_where(self.is_array())
    }

    /// The indexed store for any change, its backing's included: what `announce_shrinking`
    /// retires goes first.
    #[inline(always)]
    pub fn elements_mut(&mut self) -> &mut super::ArrayElements {
        self.announce_shrinking();
        self.elements_raw_mut_where(self.is_array())
    }

    /// What a change to an object's elements that a proof may not bound retires: the proofs
    /// that read a prototype's elements, and the running lane's array storage proofs. A change
    /// the staged `array_pop` makes in place announces itself here, as `elements_mut` does.
    #[inline(always)]
    pub(crate) fn announce_shrinking(&self) {
        // A prototype's elements answer index reads of the objects it is the prototype of.
        self.note_prototype_elements_change();
        super::array_proofs::retire_array_storage_proofs();
    }

    /// Whether its indexed store holds any index key: a dense element or hole, a sparse part or
    /// an index-keyed descriptor. Its shape then lists only its other keys.
    #[inline(always)]
    pub(crate) fn holds_index_keys(&self) -> bool {
        self.element_len_where(self.is_array()) != 0
            || self.sparse().is_some()
            || self.has_indexed_descriptors()
    }

    /// Whether its index keys are its indexed store's (`elements`, `sparse`): every object but a
    /// String wrapper, a module namespace and a deferred one, whose indices are their own.
    #[inline(always)]
    pub(crate) fn owns_indexed_store(&self) -> bool {
        self.boxed_primitive().is_none()
            && !self.is_module_namespace()
            && self.deferred_module().is_none()
    }

    /// The index keys an object's dense elements leave out, where it has any.
    #[inline(always)]
    pub(crate) fn sparse(&self) -> Option<&crate::heap::SparseElements> {
        self.extras()?.rare()?.sparse.as_deref()
    }

    /// `sparse` for a change, made present.
    pub(crate) fn sparse_mut(&mut self) -> &mut crate::heap::SparseElements {
        self.extras_mut()
            .rare_mut()
            .sparse
            .get_or_insert_with(Box::default)
    }

    /// Takes the sparse part away, leaving the object none.
    pub(crate) fn take_sparse(&mut self) -> Option<crate::heap::SparseElements> {
        let sparse = self
            .extras_mut_existing()?
            .rare_mut_existing()?
            .sparse
            .take()?;
        Some(*sparse)
    }

    /// `ArrayObject::replace_in_place` for any object's indexed store, where the caller knows
    /// `array` (`elements_where`).
    #[inline(always)]
    pub(crate) fn replace_element_in_place_where(
        &mut self,
        array: bool,
        index: usize,
        value: Value,
    ) -> bool {
        if array && self.is_inline_array_elements() {
            if self.try_store_inline_element(index, value) {
                self.note_prototype_elements_change();
                return true;
            }
            return false;
        }
        if !self
            .elements_raw_mut_where(array)
            .replace_in_place(index, value)
        {
            return false;
        }
        self.note_prototype_elements_change();
        true
    }
}
