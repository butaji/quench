//! for-in's key walk: the key snapshot a loop takes (`Vm::for_in_start`), the state
//! `ForInNext` steps through it (`Vm::for_in_next`), and the shape memo that lets a step
//! skip its key's lookup (`ForInOwnKeys`).


use super::*;
use crate::heap::ArrayElements;
use crate::vm::cache_dependents::HeldCache;
use crate::vm::enumerable_key_memo::EnumerableSlots;
use quench_edge::ShapeId;
use crate::vm::for_in_valid::{self, Valid};
use std::cell::RefCell;

mod chain_walk;
mod cursor;

/// What for-in keeps between loops: the last key snapshot (`ForInOwnKeys`), and the state of
/// the last loop that ran out of keys with the collection epoch then (`Vm::for_in_state`).
#[derive(Default)]
pub(in crate::vm) struct ForInMemo {
    own_keys: Option<HeldCache<ForInOwnKeys>>,
    spare_state: Option<(Value, u64)>,
    /// The loop that stepped last: its state with its object, snapshot and snapshot length, so a
    /// step reads them without decoding the state. The cursor stays the state's own
    /// `FOR_IN_CURSOR` element, which compiled code steps too (`staged::iteration::for_in_next`).
    /// Every collection forgets it (`Vm::for_in_forget_active`).
    active: Option<ActiveForIn>,
    /// The shapes the last key walk of an ordinary chain saw (`Vm::shape_for_in_keys`).
    walked: ForInWalk,
}

/// The chain `shape_for_in_keys` walks from its receiver, see `Vm::collect_for_in_chain`.
struct ForInChain {
    chain: smallvec::SmallVec<[(Value, ShapeId); 4]>,
    last: Option<usize>,
    receiver_slots: Option<EnumerableSlots>,
    slots_known: bool,
}

#[derive(Clone, Copy)]
struct ActiveForIn {
    state: Value,
    object: Value,
    keys: Value,
    len: usize,
}

/// The chain a key snapshot was walked over, up to the object that owns its last enumerable key,
/// each object with its shape (`Vm::shape_for_in_keys`). While each still has its shape, its
/// prototype link and no side descriptors, and the collection epoch is the one recorded, every
/// key of `keys` is still an own enumerable property of the object the walk found it on, so a
/// step over it needs no lookup (`Vm::for_in_key_is_enumerable`). One buffer serves each walk.
#[derive(Default)]
struct ForInWalk {
    keys: Option<Value>,
    epoch: u64,
    chain: Vec<(Value, ShapeId)>,
}

impl ForInWalk {
    fn record(&mut self, keys: Value, epoch: u64, chain: &[(Value, ShapeId)]) {
        self.keys = Some(keys);
        self.epoch = epoch;
        self.chain.clear();
        self.chain.extend_from_slice(chain);
    }

    fn forget(&mut self) {
        self.keys = None;
    }
}

impl ForInMemo {
    /// Drops the snapshot, whose shape a compaction renumbers, and the walk's shapes with it.
    pub(in crate::vm) fn forget_snapshot(&mut self) {
        self.own_keys = None;
        self.walked.forget();
    }
}

/// The key snapshot a for-in last took from a shape (`Vm::record_receiver_for_in_keys`): the internal
/// array of that shape's own enumerable keys, with the shape and the collection epoch. In
/// the same epoch (which no reused handle or compacted shape shares), any receiver with that
/// shape and no side descriptors has exactly these keys, each an own enumerable property, so
/// a later loop over such a receiver whose prototype is still the one listed, with the chain
/// from it still holding its cell, reuses the array (`Vm::listed_for_in_keys`), and a step of a loop walking it
/// over such a receiver needs no lookup (`Vm::for_in_snapshot_current`). No script reaches
/// the array, so loops share it.
struct ForInOwnKeys {
    shape: ShapeId,
    epoch: u64,
    keys: Value,
    /// The array of each snapshot key's slot in `shape` (`staged::iteration::FOR_IN_SLOTS`): an int,
    /// or `undefined` where no slot read answers the key (an index key, a shape with accessors).
    slot_words: Value,
    /// Each key's atom and slot in `shape`, in snapshot order.
    slots: EnumerableSlots,
    /// The receiver's prototype when listed. The snapshot is held on the chain from it to its
    /// end (`Vm::hold_chain_to_end`): a link that changes its layout or dies empties it, so each
    /// of them still has the shape it had when listed, with no side descriptors and no
    /// enumerable key.
    prototype: Value,
    /// The key the last step over a receiver of `shape` yielded, with its snapshot index: a
    /// read of that key from such a receiver is a slot read (`Vm::enumerated_key_get`), as
    /// V8 loads a property with an enumerated key.
    stepped: std::cell::Cell<Option<(Value, usize)>>,
    /// The valid slot of the states listed from this snapshot (`vm::for_in_valid`): current while the listed shape
    /// departs no object, the prototype chain keeps its layouts and no collection has finished. Reopened by
    /// `Vm::listed_valid_memo` where a write or a collection retired it.
    valid: RefCell<Option<Valid>>,
}

impl ForInOwnKeys {
    /// The snapshot array, while it holds the keys of `shape` in `epoch`.
    fn keys(&self, shape: ShapeId, epoch: u64) -> Option<Value> {
        (self.shape == shape && self.epoch == epoch).then_some(self.keys)
    }

}

impl Vm {
    /// The memo's snapshot (`ForInOwnKeys`) for `receiver`: a shape-keyed object of its shape
    /// whose prototype is the one listed, while the snapshot stands (its chain from the prototype
    /// keeps its layouts), in the same epoch. None of the prototypes has an enumerable key then,
    /// as when listed.
    pub fn listed_for_in_keys(&self, receiver: Value) -> Option<Value> {
        let held = self.shape.for_in.own_keys.as_ref()?;
        let data = self.shape_keyed_object(receiver)?;
        held.with(|listed| {
            (data.proto() == listed.prototype)
                .then(|| listed.keys(data.shape(), self.heap.collection_epoch()))
                .flatten()
        })
        .flatten()
    }

    /// Whether the walk recorded for the snapshot `keys` still holds over `object`: `object` is the
    /// walk's receiver, and each object of the walk has its recorded shape, no side descriptors,
    /// and the prototype link the walk followed (`ForInWalk`). Nothing else is read.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn for_in_walk_holds(&self, object: Value, keys: Value) -> bool {
        let walked = &self.shape.for_in.walked;
        if walked.keys != Some(keys) || walked.epoch != self.heap.collection_epoch() {
            return false;
        }
        let chain = walked.chain.as_slice();
        if chain.first().is_none_or(|&(first, _)| first != object) {
            return false;
        }
        chain
            .iter()
            .enumerate()
            .all(|(index, &(walked_object, shape))| {
                self.object_data(walked_object).is_some_and(|data| {
                    data.shape() == shape
                        && !data.has_side_descriptors(self.heap.extras_arena())
                        && chain
                            .get(index + 1)
                            .is_none_or(|&(next, _)| data.proto() == next)
                })
            })
    }

    /// `object_for_in_key_is_enumerable` for `key` of the snapshot `keys` over `object`. A key the
    /// recorded walk still holds for is an own enumerable property of `object` (`for_in_walk_holds`),
    /// so no lookup is made. Any other step takes the walk, which skips a key deleted or made
    /// non-enumerable since the snapshot.
    #[inline]
    fn for_in_key_is_enumerable(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        keys: Value,
        key: Value,
    ) -> Result<bool, JsError> {
        if self.for_in_walk_holds(object, keys) {
            return Ok(true);
        }
        self.object_for_in_key_is_enumerable(p, object, key)
    }

    /// `base[key]` where `key` is the one the last for-in step over a receiver of `base`'s
    /// shape yielded (`ForInOwnKeys::stepped`): that key's slot in the shape, a data property
    /// as the shape has no accessor, holds the value. `None` for any other read.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn enumerated_key_get(&self, base: Value, key: Value) -> Option<Value> {
        let held = self.shape.for_in.own_keys.as_ref()?;
        let (_, index) = held
            .with(|listed| listed.stepped.get())
            .flatten()
            .filter(|&(stepped, _)| stepped == key)?;
        let data = self.shape_keyed_object(base)?;
        let shape = data.shape();
        let epoch = self.heap.collection_epoch();
        let (atom, slot) = held
            .with(|listed| {
                listed.keys(shape, epoch)?;
                listed.slots.get(index).copied()
            })
            .flatten()?;
        if self.shape_may_have_accessors(shape) || !self.plain_named_key(atom) {
            return None;
        }
        // SAFETY: the snapshot recorded this slot of `shape`, the receiver's shape.
        Some(unsafe { self.heap.property_get_unchecked(data, slot.index()) })
    }

    /// `base[key]` of a string `key` that names no array index, where the shapes alone answer:
    /// the slot of the key a for-in just stepped to (`enumerated_key_get`), or a read by its
    /// atom as a named read is, through the (shape, key) proofs (`plain_named_load`, which
    /// refuses index atoms). `None` for any other key, or a read those decline.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn plain_string_keyed_get(&mut self, base: Value, key: Value) -> Option<Value> {
        if let Some(value) = self.enumerated_key_get(base, key) {
            return Some(value);
        }
        let atom = self.lookup_string_atom(key)?;
        self.plain_named_load(base, atom)
    }
}

impl Vm {
    /// The array of for-in `keys` with `prototype`.
    pub(super) fn alloc_for_in_key_array(&mut self, keys: &[Value], prototype: Value) -> Value {
        let elements = ArrayElements::from_slice(&mut self.heap.element_arena, keys);
        self.heap.alloc_new_array(Self::empty_object(prototype), elements)
    }
}
