//! Property read cache entries: the field and accessor entries, and their site tables.

use super::*;
use quench_edge::LayoutId;
use quench_edge::ShapeId;

#[derive(Clone, Copy, PartialEq, Eq)] // AUDIT(TOD-2541 #71c) open work order (do it, then delete this comment; never delete it unfixed): Measure this AoS against column-per-field, then split it into one column per field if the measurement wins.
pub struct FieldCache {
    pub receiver: u32,
    pub holder: u32,
    pub slot: u16,
    /// The layout id (`Object::layout_id`) of the object the entry was recorded with, where that
    /// object was at hand, else `NO_FIELD_HOLDER_LAYOUT`. For a holder read it is the holder's,
    /// naming its exact shape `holder` (`layouts::auxiliary`), so a read may guard the holder's
    /// whole header in one compare. For an own read it is the receiver's, naming its shape
    /// `receiver` and its storage form, which `NativeFieldLoad::formed` carries.
    pub(in crate::vm) holder_id: u32,
}

impl FieldCache {
    /// The entry of an own data field at `slot` of receivers of exact shape `receiver`.
    #[inline(always)]
    pub const fn own(receiver: ShapeId, slot: u16) -> Self {
        Self {
            receiver: receiver.raw(),
            holder: NO_FIELD_HOLDER,
            slot,
            holder_id: NO_FIELD_HOLDER_LAYOUT,
        }
    }

    /// The entry of an own data field at `slot` of `receiver`, which keeps the receiver's layout
    /// id beside its shape. The layout is left out where the receiver is not of its exact shape
    /// (a dictionary or exotic receiver), since the id then names more than the entry's shape.
    #[inline(always)]
    pub(in crate::vm) fn own_formed(receiver: &Object, slot: u16) -> Self {
        let shape = receiver.shape();
        let holder_id = if receiver.exact_shape() == shape {
            receiver.layout_id()
        } else {
            NO_FIELD_HOLDER_LAYOUT
        };
        Self {
            receiver: shape,
            holder: NO_FIELD_HOLDER,
            slot,
            holder_id,
        }
    }
}

/// The internal keys of a bound function's environment object.
pub(in crate::vm) const BOUND_TARGET_KEY: &str = "\0quench:bound-target";

pub(in crate::vm) const BOUND_THIS_KEY: &str = "\0quench:bound-this";

pub(in crate::vm) const BOUND_ARGS_KEY: &str = "\0quench:bound-args";

pub const NO_FIELD_HOLDER: u32 = field_cache_layout::NO_HOLDER;

/// The holder layout id an entry holds where no holder object was at hand (`FieldCache::holder_id`).
pub(in crate::vm) const NO_FIELD_HOLDER_LAYOUT: u32 = field_cache_layout::NO_HOLDER_LAYOUT;

/// Where an accessor field cache's holder keeps its getter (`AccessorFieldCache::slot_accessor`):
/// in the slot itself (`ShapeAttributes::slot_getter`), in the slot's pair cell
/// (`slot_accessor_pair`), or where its attributes say (the shape's accessor table).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::vm) enum SlotAccessor {
    Getter,
    Pair,
    Attributes,
}

/// A field site's read of an accessor of a shaped receiver, its own or on a prototype: it
/// holds while the receiver keeps its shape and prototype and the chain to `holder` keeps the
/// layout it was proved under, `holder`'s `slot` attributes carrying the getter.
#[derive(Clone, Copy)]
pub(in crate::vm) struct AccessorFieldCache {
    pub(in crate::vm) receiver: u32,
    /// The receiver's layout id (`Object::layout_id`): its shape and prototype in one word,
    /// which an ordinary receiver's hit compares instead of each.
    pub(in crate::vm) layout: LayoutId,
    /// The receiver's prototype, where the chain to `holder` starts.
    pub(in crate::vm) prototype: Value,
    /// The prototype holding the accessor, or `OWN_ACCESSOR` for the receiver itself, whose
    /// own slot each receiver of the shape fills with its own accessor.
    pub(in crate::vm) holder: Value,
    pub(in crate::vm) slot: u16,
    /// Where the holder's shape keeps the accessor at `slot` (`SlotAccessor`): the shape the
    /// entry proves (the receiver's for `OWN_ACCESSOR`, else the prototype holder's, which the
    /// cell covers) fixes it.
    pub(in crate::vm) slot_accessor: SlotAccessor,
    /// The validity cell of the chain from `prototype` to `holder` (`Vm::chain_cell`); for an
    /// own accessor, of no prototype.
    pub(in crate::vm) cell: crate::heap::ChainCell,
    /// The site's next older entry in `Vm::accessor_fields`, or `NO_ACCESSOR_FIELD`.
    pub(in crate::vm) next: u32,
    /// The accessor function whose call `answer` stands for, or undefined: a read site's
    /// getter (`Vm::getter_entry_read`).
    /// The forward holds while the holder still holds this function: its body, and so what
    /// `answer` derived from it, is the function's own.
    pub(in crate::vm) getter: Value,
    /// What the call of `getter` on a receiver of the entry's layout does, without a call
    /// (getters-as-calls.md, trivial accessors).
    pub(in crate::vm) answer: AccessorForward,
}

/// What an accessor entry's function does for a receiver of its layout
/// (`AccessorFieldCache::answer`), recognized once from its body: a field read at a
/// fixed slot, a constant, or the receiver itself. `None` is no forward: the call runs.
#[derive(Clone, Copy)]
pub enum AccessorForward {
    None,
    /// `return this.f` or `return this.#f`: that read's field entry, which proves the
    /// receiver's shape itself (an own or holder entry of a public name; a private name's
    /// own slot under the getter's home).
    Field(FieldCache),
    /// `return k` of a primitive `k` that is no heap value.
    Constant(Value),
    /// `return this` of a function with its own `this` binding.
    Receiver,
}

/// A cache site without an accessor entry (`Vm::accessor_field_indices`).
pub(in crate::vm) const NO_ACCESSOR_FIELD: u32 = object::MRU_CHAIN_END;

/// Receiver shapes one site's inherited entries remember: a method inherited from beyond the
/// immediate prototype read on instances of several subclasses (DeltaBlue's constraints)
/// reaches one site with a shape per class. A further shape reuses the oldest entry.
pub(in crate::vm) const INHERITED_FIELD_CACHE_WAYS: usize = 4;

// Reusing the oldest entry unlinks it from an older-than-head predecessor.
const _: () = assert!(INHERITED_FIELD_CACHE_WAYS > 1);

/// Receiver shapes one site's accessor entries remember (`Vm::record_accessor_entry`). A
/// getter on a prototype is read from instances that differ by which fields their factory
/// set, as Air's `Arg` kinds do (about ten shapes reading `isStack`); a site past its ways
/// leaves the lane at each miss and evicts an entry another shape needs next.
pub(in crate::vm) const ACCESSOR_FIELD_CACHE_WAYS: usize = 16;

pub const NO_FIELD_RECEIVER: u32 = field_cache_layout::NO_RECEIVER;

/// A cache site without an inherited entry (`Vm::inherited_field_indices`).
pub(in crate::vm) const NO_INHERITED_FIELD: u32 = object::MRU_CHAIN_END;

// A cached add proves every prototype up to this depth. Node's stream objects (an
// `IncomingMessage` above `Readable`, `Stream`, `EventEmitter` and `Object.prototype`) add
// their fields five prototypes below the chain's end; deeper chains stay uncached. Every
// entry carries this many shapes, and recorded adds proved at most four (V8-v7, npm
// TypeScript and ESLint census, `field_add_cache_depth_counts`, 2026-10-23), so eight keeps
// the streams' five with room and halves the sixteen an inherited read keeps.
pub(in crate::vm) const FIELD_ADD_CACHE_MAX_PROTO_DEPTH: usize = 8;

/// Bits of a keyed add's index into `Vm::keyed_adds`.
pub(in crate::vm) const KEYED_ADD_INDEX_BITS: u32 = 8;

/// Keyed adds the VM remembers, direct-mapped by source shape and key: express's JSON body
/// path makes fifteen a request into header and parameter objects, whose shapes repeat.
pub(in crate::vm) const KEYED_ADD_ENTRIES: usize = 1 << KEYED_ADD_INDEX_BITS;

/// Source shapes one add site remembers; the oldest is evicted beyond this. Objects whose
/// optional fields are assigned in varying order reach one add site with several shapes.
pub(in crate::vm) const FIELD_ADD_CACHE_WAYS: usize = 4;

/// The empty entry (`field_cache_layout::EMPTY`), which a fresh cache site holds.
pub(in crate::vm) const EMPTY_CACHE: FieldCache = FieldCache {
    receiver: field_cache_layout::EMPTY.receiver,
    holder: field_cache_layout::EMPTY.holder,
    slot: field_cache_layout::EMPTY.slot as u16,
    holder_id: field_cache_layout::EMPTY.holder_id,
};

/// Stored as its `FieldCacheWords`, which complement the entry against `EMPTY`, so the empty entry is zero words.
impl site_table::SiteEntry for FieldCache {
    type Stored = FieldCacheWords;
    #[inline(always)]
    fn store(self) -> FieldCacheWords {
        FieldCacheWords::encode(
            self.receiver,
            self.holder,
            u32::from(self.slot),
            self.holder_id,
        )
    }
    #[inline(always)]
    fn load(stored: FieldCacheWords) -> Self {
        let (receiver, holder, slot, holder_id) = stored.decode();
        Self {
            receiver,
            holder,
            slot: slot as u16,
            holder_id,
        }
    }
}

// SAFETY: four `u32` words, with no padding, and every bit pattern valid.
unsafe impl site_table::StoredWords for FieldCacheWords {}
