//! Ordinary object and array records: their header, storage forms and native layout facts.

use quench_rows::ShapeId;

use super::*;
use quench_edge::{ShapeId, LayoutId};

/// The header words of an object with prototype `proto` and inline storage of `shape`, as
/// `Object::with_property_storage` sets them: derived once by a construct plan, so each
/// planned construction allocates without encoding the prototype or the storage again.
#[derive(Clone, Copy)]
pub struct InlineObjectHeader {
    /// The interned header (`Object::layout`).
    pub(super) layout: LayoutId,
}

/// An object literal site's header (`Vm::object_site_header`): the interned layout word. Entry 0
/// of the layout table has a null prototype, which no literal's has, so it stores the empty site.
impl crate::vm::site_table::SiteEntry for InlineObjectHeader {
    type Stored = u32;
    #[inline]
    fn store(self) -> u32 {
        self.layout.raw()
    }
    #[inline]
    fn load(layout: u32) -> Self {
        Self { layout: LayoutId::from_raw(layout) }
    }
}

impl InlineObjectHeader {
    /// Whether this is no site's header (`EMPTY`, an empty site entry).
    #[inline]
    pub(crate) fn is_empty(self) -> bool {
        self.layout == Self::EMPTY.layout
    }

    /// The inline shape this header stores.
    #[inline]
    pub(crate) fn shape(self) -> ShapeId {
        ValueVec::from_parts(0, super::super::layouts::word(self.layout) as u32).shape()
    }

    /// The header of an object of layout `layout`, an empty receiver template's
    /// (`Vm::edge_receiver`).
    pub(crate) fn of_layout(layout: LayoutId) -> Self {
        Self { layout }
    }

    /// No receiver's header: an unplanned entry's, which no construction reads.
    pub(crate) const EMPTY: Self = Self { layout: LayoutId::from_raw(0) };

    #[inline]
    pub fn of(proto: Value, shape: ShapeId) -> Self {
        // Undefined values are narrow, so inline storage of them has no extras or arena to make.
        let object = Object::with_inline_values(proto, shape, &[])
            .expect("undefined inline values are narrow");
        Self {
            layout: object.layout,
        }
    }

    /// The header words of an object with prototype `proto` whose `shape`'s values live in an
    /// arena run (`Object::from_run_header`), as `Object::with_property_storage` sets them
    /// apart from the run's position.
    #[inline]
    pub fn of_run(proto: Value, shape: ShapeId, extras: &mut ExtrasArena, elements: &mut ElementArena) -> Self {
        Self::of_storage(proto, ValueVec::from_parts(0, shape), extras, elements)
    }

    pub(super) fn of_storage(
        proto: Value,
        storage: ValueVec,
        extras: &mut ExtrasArena,
        elements: &mut ElementArena,
    ) -> Self {
        // Its inline values are `undefined`, which the payload word holds, so the object has
        // no extras and nothing to drop.
        let object = std::mem::ManuallyDrop::new(Object::with_property_storage(
            proto,
            storage,
            [Value::UNDEFINED; INLINE_PROPERTY_COUNT],
            extras,
            elements,
        ));
        Self {
            layout: object.layout,
        }
    }
}

#[repr(C)]
/// Where an object outside dictionary storage keeps its values (`Object::exact_storage`).
#[derive(Clone, Copy)]
pub(crate) enum ExactStorage {
    /// No extras and no inline storage: an arena run from this start.
    Plain(usize),
    /// No extras: the inline slots, narrow, in the payload word.
    PackedInline,
    /// Behind extras, as a prototype's or an object with a wide inline value: the inline
    /// slots there, or an arena run (`Object::properties`).
    Extended { inline: bool },
    /// No extras: a narrow run (`value_vec::NARROW_FORM`) from this start.
    Narrow,
}

#[repr(C, packed(4))]
/// An ordinary object's record. Its words are `ObjectHead` (`staged::record_heads`), which the
/// stencils read by offset: the payload word (`ObjectHead::payload`: with `ObjectExtras`,
/// `EXTRAS_TAG` and a pointer to them; without, the inline values, the storage position, or an
/// array's element backing) and the layout id (`ObjectHead::layout`, interned in `heap::layouts`,
/// which keeps the prototype, the `OBJECT_*` flags and the shape, so the record keeps four bytes
/// for them where it kept eight). Field accesses reach the head through `Deref`.
pub struct Object {
    pub(super) head: ObjectHead,
}

// SAFETY: an `Object` is its `ObjectHead`, two integers with no address: the payload word (an inline
// value word, a storage position, or `EXTRAS_TAG` and an extras arena id) and the layout id, whose row
// the snapshot keeps (`layouts::snapshot_rows`). `packed(4)` leaves no padding, every bit pattern is a
// valid head, and the record has no drop glue.
unsafe impl crate::heap::side_arena::Relocatable for Object {}

impl std::ops::Deref for Object {
    type Target = ObjectHead;
    #[inline]
    fn deref(&self) -> &ObjectHead {
        &self.head
    }
}

impl std::ops::DerefMut for Object {
    #[inline]
    fn deref_mut(&mut self) -> &mut ObjectHead {
        &mut self.head
    }
}

/// The storage position of an object without property values (`ValueVec::new`): the only
/// one an array without extras has, as its payload word holds its element backing instead.
pub(super) const EMPTY_POSITION: u32 = ValueVec::new().into_parts().0 & VALUE_VEC_START_BITS;

/// Storage forms whose complete layout is in the ordinary object's record.
/// This is an observation until a native receiver guard establishes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlainPropertyStorage {
    PackedInline,
    Arena,
}

/// Layout facts for the generated read-only ordinary-object field path. Keep these derived
/// from the authoritative storage declarations; native code checks the object and extras
/// representation bits before using any offset below.
pub(in crate::heap) const NATIVE_OBJECT_RECORD_SIZE: usize = std::mem::size_of::<Object>();

pub(in crate::heap) const NATIVE_OBJECT_RECORD_ALIGN: usize = std::mem::align_of::<Object>();

/// Where a record keeps its layout id; the header words are in the layout's table entry
/// (`heap::layouts::table_base`), `meta` at `NATIVE_OBJECT_META_OFFSET` and `auxiliary` at
/// `NATIVE_OBJECT_AUXILIARY_OFFSET` within it.
pub(in crate::heap) const NATIVE_OBJECT_LAYOUT_OFFSET: usize =
    std::mem::offset_of!(Object, head) + std::mem::offset_of!(ObjectHead, layout);

pub(in crate::heap) const NATIVE_OBJECT_META_OFFSET: usize =
    crate::staged::object_encoding::META_OFFSET;

pub(in crate::heap) const NATIVE_OBJECT_AUXILIARY_OFFSET: usize = 0;

/// An object's two header words as its layout's entry holds them (`heap::layouts`): the
/// auxiliary word low, `meta` high.
#[inline(always)]
pub(super) const fn header_word(meta: u32, auxiliary: u32) -> u64 {
    auxiliary as u64 | (meta as u64) << u32::BITS
}

pub(in crate::heap) const NATIVE_OBJECT_PAYLOAD_OFFSET: usize =
    std::mem::offset_of!(Object, head) + std::mem::offset_of!(ObjectHead, payload);

/// Where the extras record's fields are (`ExtrasRecord`, whose layout `staged::object_extras` defines).
pub(in crate::heap) const NATIVE_OBJECT_EXTRAS_ARENA_START_OFFSET: usize =
    crate::heap::extras_arena::RECORD_ARENA_START_OFFSET;

pub(in crate::heap) const NATIVE_OBJECT_EXTRAS_ELEMENT_FACTS_OFFSET: usize =
    crate::heap::extras_arena::RECORD_ELEMENT_FACTS_OFFSET;

pub(in crate::heap) const NATIVE_OBJECT_EXTRAS_INLINE_VALUES_OFFSET: usize =
    crate::heap::extras_arena::RECORD_INLINE_PROPERTIES_OFFSET;

pub(in crate::heap) const NATIVE_OBJECT_INLINE_STORAGE_MASK: u32 = OBJECT_INLINE_STORAGE;

pub(in crate::heap) const NATIVE_OBJECT_INLINE_FORM: u32 = crate::value_vec::INLINE_FORM;

pub(in crate::heap) const NATIVE_OBJECT_NARROW_RUN_TAG: u64 = NARROW_RUN_TAG;

pub(in crate::heap) const NATIVE_OBJECT_EXTRAS_FORM: u32 = crate::value_vec::EXTRAS_FORM;

pub(in crate::heap) const NATIVE_OBJECT_ARRAY_MASK: u32 = OBJECT_ARRAY;

pub(in crate::heap) const NATIVE_OBJECT_EXTRAS_TAG: u64 = EXTRAS_TAG;

pub(in crate::heap) const NATIVE_OBJECT_EXTRAS_TAG_MASK: u64 = EXTRAS_TAG_MASK;

pub(in crate::heap) const NATIVE_OBJECT_PROTO_MASK: u32 = PROTO_INDEX_BITS;

pub(in crate::heap) const NATIVE_OBJECT_PROTO_RECORD_BASE: u32 = PROTO_OBJECT_RECORD_BASE;

pub(in crate::heap) const NATIVE_OBJECT_PROTO_RECORD_END: u32 = PROTO_ARRAY_RECORD_BASE;

impl Object {
    /// The object of stored `words` (`stored_words`): a bitwise copy that shares its record's
    /// extras and owns nothing, for a copy to `duplicate` (`Heap::object_copy`).
    pub(crate) fn from_stored_words(payload: u64, layout: u32) -> Self {
        Self {
            head: ObjectHead { payload, layout },
        }
    }

    /// A copy of this object: the word copies bit for bit, and a copy with extras owns a new
    /// record and rare slot (`ExtrasArena::duplicate`). Objects own their extras, so there is no
    /// `Clone` for them, and no `Drop`: a dead object's record is released by its sweep
    /// (`release_storage`).
    pub(crate) fn duplicate(&self, extras: &mut ExtrasArena) -> Self {
        let payload = match self.extras_id() {
            Some(id) => Self::tag_extras(extras.duplicate(id).expect("the object extras arena's range")),
            // An array's word is its element backing, which the object alone does not own
            // (`ArrayObject::duplicate` copies it).
            None if self.meta() & OBJECT_ARRAY != 0 => u64::from(EMPTY_POSITION),
            None => self.payload,
        };
        Self {
            head: ObjectHead {
                payload,
                layout: self.layout,
            },
        }
    }
}
/// An array: its object, which keeps named properties in the arena, and its dense element
/// backing. The backing has no field of its own: without extras, the object's payload word
/// is its header pointer (`ArrayElements::into_raw`), as an array without extras holds no
/// property store (`Object::set_storage_position`); with extras, they hold it
/// (`ObjectExtras::elements`). `OBJECT_ARRAY` tells the object's own readers which.
#[repr(C)]
pub struct ArrayObject {
    pub(super) object: Object,
}

// SAFETY: an `ArrayObject` is its `Object` alone (`repr(C)`, no other field), which holds no address.
unsafe impl crate::heap::side_arena::Relocatable for ArrayObject {}

impl ArrayObject {
    /// Whether the record carries the array flag a restore checks (`validate_restored_codes`).
    pub(crate) fn has_array_flag(&self) -> bool {
        self.object.is_array()
    }
}

/// Native read-only layout facts for `ArrayObject`, kept beside its field declarations.
pub(in crate::heap) const NATIVE_ARRAY_RECORD_SIZE: usize = std::mem::size_of::<ArrayObject>();

pub(in crate::heap) const NATIVE_ARRAY_RECORD_ALIGN: usize = std::mem::align_of::<ArrayObject>();

/// Where an array record without extras keeps its backing's header pointer: its object's
/// payload word. With extras (`NATIVE_OBJECT_EXTRAS_TAG`), the word points at them, and
/// they hold it at `NATIVE_ARRAY_EXTRAS_ELEMENTS_OFFSET`.
pub(in crate::heap) const NATIVE_ARRAY_ELEMENTS_OFFSET: usize =
    std::mem::offset_of!(ArrayObject, object) + NATIVE_OBJECT_PAYLOAD_OFFSET;

pub(in crate::heap) const NATIVE_ARRAY_EXTRAS_ELEMENTS_OFFSET: usize =
    crate::heap::extras_arena::RECORD_ELEMENTS_OFFSET;

/// Where an array record's object part (`Object`: meta, auxiliary, payload) starts.
pub(in crate::heap) const NATIVE_ARRAY_OBJECT_OFFSET: usize =
    std::mem::offset_of!(ArrayObject, object);

pub(in crate::heap) const NATIVE_FUNCTION_RECORD_SIZE: usize =
    std::mem::size_of::<FunctionRecord>();

pub(in crate::heap) const NATIVE_FUNCTION_OBJECT_OFFSET: usize =
    std::mem::offset_of!(FunctionRecord, object);

pub(in crate::heap) const NATIVE_COLLECTION_RECORD_SIZE: usize =
    std::mem::size_of::<CollectionRecord>();

pub(in crate::heap) const NATIVE_COLLECTION_OBJECT_OFFSET: usize =
    std::mem::offset_of!(CollectionRecord, object);
