//! Prototype links: the encoded reference an object keeps to its prototype, and its windows.

use super::*;
use quench_edge::{ShapeId, LayoutId};

/// Bits of `Object::meta` holding the prototype's heap reference. The field is partitioned
/// by reference family: legacy slot indices, then one range per direct record space, then
/// the null and undefined sentinels at the top.
pub(super) const PROTO_NULL: u32 = PROTO_INDEX_BITS;

pub(super) const PROTO_UNDEFINED: u32 = PROTO_INDEX_BITS - 1;

/// The legacy slots a heap reserves, every one of which a window link names (`heap::slots`).
pub(crate) const LEGACY_SLOT_CAPACITY: usize = MAX_HEAP_CELLS;

/// Window sizes of the prototype link space, one per family. A record space may grow past its
/// window (`records.rs` capacities); a record past it that becomes a prototype takes an overflow
/// link (`heap::prototypes`), codes from `PROTO_RECORD_END` up to the sentinels.
pub(super) const OBJECT_PROTO_WINDOW: usize = PROTO_RECORD_WINDOW;

pub(super) const ARRAY_PROTO_WINDOW: usize = PROTO_RECORD_WINDOW;

pub(super) const FUNCTION_PROTO_WINDOW: usize = PROTO_RECORD_WINDOW;

pub(super) const PROMISE_PROTO_WINDOW: usize = PROTO_RECORD_WINDOW;

pub(super) const ITERATOR_PROTO_WINDOW: usize = PROTO_RECORD_WINDOW;

pub(super) const COLLECTION_PROTO_WINDOW: usize = PROTO_RECORD_WINDOW;

pub(super) const PROTO_FUNCTION_RECORD_BASE: u32 =
    PROTO_ARRAY_RECORD_BASE + ARRAY_PROTO_WINDOW as u32;

pub(super) const PROTO_PROMISE_RECORD_BASE: u32 =
    PROTO_FUNCTION_RECORD_BASE + FUNCTION_PROTO_WINDOW as u32;

pub(super) const PROTO_ITERATOR_RECORD_BASE: u32 =
    PROTO_PROMISE_RECORD_BASE + PROMISE_PROTO_WINDOW as u32;

pub(super) const PROTO_COLLECTION_RECORD_BASE: u32 =
    PROTO_ITERATOR_RECORD_BASE + ITERATOR_PROTO_WINDOW as u32;

pub(super) const PROTO_RECORD_END: u32 =
    PROTO_COLLECTION_RECORD_BASE + COLLECTION_PROTO_WINDOW as u32;

/// The link of `prototype`, record `id` of a family whose window starts at `base` and holds
/// `window` links: its window link while `id` fits, else an overflow link (`heap::prototypes`),
/// so a record space may grow past its window and its records still serve as prototypes.
#[inline]
pub(super) fn windowed(prototype: Value, base: u32, window: usize, id: u32) -> u32 {
    if (id as usize) < window {
        base + id
    } else {
        overflow_link(prototype)
    }
}

/// The overflow link of `prototype` (`heap::prototypes`): past every window, below the sentinels.
#[cold]
#[inline(never)]
pub(super) fn overflow_link(prototype: Value) -> u32 {
    let codes = (PROTO_UNDEFINED - PROTO_RECORD_END) as usize;
    let index = super::super::prototypes::intern(prototype.to_bits(), codes)
        .expect("prototype links exhausted: every out-of-window code is taken");
    PROTO_RECORD_END + index
}

/// An object's encoded prototype reference (`PROTO_INDEX_BITS`). Equal links name the same
/// prototype, so a chain walk compares links instead of decoding each to a `Value`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ProtoLink(pub(super) u32);

impl ProtoLink {
    pub(crate) const NULL: Self = Self(PROTO_NULL);

    /// The link naming `prototype`, an object or null (`Object::encode_proto`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn of(prototype: Value) -> Self {
        Self(Object::encode_proto(prototype))
    }

    /// The link whose encoding is `bits` (`bits`'s inverse).
    #[inline]
    pub(crate) fn from_bits(bits: u32) -> Self {
        Self(bits)
    }

    /// The link as the object header encodes it (`OBJECT.proto_mask`).
    #[inline]
    pub fn bits(self) -> u32 {
        self.0
    }

    /// The layout id of an ordinary object linked here whose exact shape is `shape` and whose
    /// values are a plain arena run: no flag, no storage-form bit (`header_word`). It is the one
    /// representation of the class a construction of more fields than inline storage holds
    /// makes, which an ahead image's guard names as a link-time immediate (`Symbol::GuardLayout`).
    pub fn arena_layout(self, shape: ShapeId) -> LayoutId {
        super::super::layouts::intern(header_word(self.0, shape.raw()))
    }

    /// The window link naming object record `id`; `None` past the object window, where the
    /// record's link (if it is a prototype) is an overflow link (`heap::prototypes`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn object_record(id: u32) -> Option<Self> {
        ((id as usize) < OBJECT_PROTO_WINDOW).then_some(Self(PROTO_OBJECT_RECORD_BASE + id))
    }

    /// The object record this link names, if it names one.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn object_record_id(self) -> Option<u32> {
        // The object range starts at a power of two above its own power-of-two span, so a
        // link in it holds the record id in its low bits: a mask, which addresses the record
        // without the subtracted base as a 64-bit displacement.
        // `staged::object::proto_object_record_id` over u32, which keeps hot readers' registers free.
        let span = OBJECT_PROTO_WINDOW as u32;
        (self.0 & !(span - 1) == PROTO_OBJECT_RECORD_BASE).then_some(self.0 & (span - 1))
    }

    /// The prototype this link names, decoded (`Object::encode_proto`'s inverse).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn prototype(self) -> Value {
        match self.0 {
            PROTO_NULL => Value::NULL,
            PROTO_UNDEFINED => Value::UNDEFINED,
            index if index < PROTO_OBJECT_RECORD_BASE => Value::heap(index),
            index if index < PROTO_ARRAY_RECORD_BASE => {
                Value::direct_object(index - PROTO_OBJECT_RECORD_BASE)
            }
            index if index < PROTO_FUNCTION_RECORD_BASE => {
                Value::direct_array(index - PROTO_ARRAY_RECORD_BASE)
            }
            index if index < PROTO_PROMISE_RECORD_BASE => {
                Value::direct_function(index - PROTO_FUNCTION_RECORD_BASE)
            }
            index if index < PROTO_ITERATOR_RECORD_BASE => {
                Value::direct_promise(index - PROTO_PROMISE_RECORD_BASE)
            }
            index if index < PROTO_COLLECTION_RECORD_BASE => {
                Value::direct_iterator(index - PROTO_ITERATOR_RECORD_BASE)
            }
            index if index < PROTO_RECORD_END => {
                Value::direct_collection(index - PROTO_COLLECTION_RECORD_BASE)
            }
            index => Value::from_bits(super::super::prototypes::bits(index - PROTO_RECORD_END)),
        }
    }
}
