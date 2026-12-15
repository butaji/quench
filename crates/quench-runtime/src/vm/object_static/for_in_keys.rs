//! for-in's key walk: the key snapshot a loop takes (`Vm::for_in_start`), the state
//! `ForInNext` steps through it (`Vm::for_in_next`), and the shape memo that lets a step
//! skip its key's lookup (`ForInOwnKeys`).


use super::*;
use crate::heap::ArrayElements;
use crate::code_dependencies::{DependentCode, space, subscribe};
use crate::staged::iteration::{
    FOR_IN_CURSOR, FOR_IN_KEYS, FOR_IN_NO_MEMO, FOR_IN_OBJECT, FOR_IN_SLOTS, FOR_IN_STATE_LEN,
    FOR_IN_VALID, concrete_for_in_next,
};
use crate::vm::cache_dependents::HeldCache;
use crate::vm::enumerable_key_memo::EnumerableSlots;
use quench_edge::ShapeId;
use crate::vm::for_in_valid::{self, Valid, base as flags_base};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

mod chain_walk;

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
    /// The state a for-in over `source` steps (`ForInNext`): its object and key snapshot,
    /// at the first key. `null` and `undefined` list no key.
    pub(in crate::vm) fn for_in_start(
        &mut self,
        p: &ResidualProgram,
        source: Value,
    ) -> Result<Value, JsError> {
        if source.is_null() || source.is_undefined() {
            let keys = self.array_of(&[]);
            return Ok(self.for_in_state(Value::UNDEFINED, keys));
        }
        let object = self.box_object(source)?;
        if let Some(keys) = self.listed_for_in_keys(object) {
            return Ok(self.for_in_state(object, keys));
        }
        let root = self.heap.root(object);
        let keys = self.object_for_in_keys(p, object);
        let object = self.heap.root_value(root).expect("rooted for-in object");
        self.heap.release_root(root);
        Ok(self.for_in_state(object, keys?))
    }

    /// `for_in_state` for the lane's `ForInStart` over an object the memo lists.
    pub fn for_in_state_in_lane(&mut self, object: Value, keys: Value) -> Value {
        self.for_in_state(object, keys)
    }

    /// The for-in state over `object` and its key snapshot `keys`, at the first key, with the
    /// memo of the snapshot's validity (`for_in_state_record`). Only its loop's steps read a
    /// state, and none after it runs out of keys (`Vm::for_in_next`), so a state spared then
    /// whose record no collection has passed since is taken over instead of allocating one.
    fn for_in_state(&mut self, object: Value, keys: Value) -> Value {
        let state = self.for_in_state_record(object, keys);
        // The new loop steps next: it becomes the active one.
        if let Some(len) = self.heap.array(keys).map(|keys| keys.elements(self.heap.extras_arena()).len(self.heap.element_arena())) {
            self.shape.for_in.active = Some(ActiveForIn {
                state,
                object,
                keys,
                len,
            });
        }
        state
    }

    /// The state record of a new loop: its object, snapshot and first cursor, with the memo of the snapshot's
    /// validity where `keys` is the one last listed for the object's shape (`for_in_memo`).
    fn for_in_state_record(&mut self, object: Value, keys: Value) -> Value {
        let (slot, slot_words) = self
            .for_in_memo(object, keys)
            .unwrap_or((FOR_IN_NO_MEMO, Value::UNDEFINED));
        let mut elements = [Value::integer(0); FOR_IN_STATE_LEN];
        elements[FOR_IN_OBJECT] = object;
        elements[FOR_IN_KEYS] = keys;
        elements[FOR_IN_VALID] = Value::from_bits(slot);
        elements[FOR_IN_SLOTS] = slot_words;
        let epoch = self.heap.collection_epoch();
        if let Some(state) = self.take_spared_state(epoch) {
            let mut edge = self
                .heap
                .array_mutation(state)
                .expect("spared for-in state");
            for (index, value) in elements.into_iter().enumerate() {
                edge.write_element(index, value);
            }
            return state;
        }
        // Its own backing, not a young run, which the cursor's first write would copy.
        let backing = ArrayElements::from_slice(&mut self.heap.element_arena, &elements);
        let object = self.heap.fresh_array(self.proto.array, backing);
        self.heap.alloc_array(object)
    }

    /// The memo of a state over `object` and `keys` (`for_in_state_record`): the flag's slot and the listed slot words,
    /// where `keys` is the snapshot listed for `object`'s shape. `None` where it is not, or `object` is no ordinary object.
    fn for_in_memo(&mut self, object: Value, keys: Value) -> Option<(u64, Value)> {
        let shape = self.object_data(object)?.shape();
        let (prototype, slot_words) = self.shape.for_in.own_keys.as_ref()?.with(|listed| {
            (listed.keys == keys && listed.shape == shape)
                .then_some((listed.prototype, listed.slot_words))
        })??;
        let memo = self.listed_valid_memo(shape, prototype)?;
        Some((memo, slot_words))
    }

    /// The memo of the listed snapshot's valid slot while it is current; otherwise a new slot, held on the listed
    /// `shape`'s departure, the collection event and the chain from `prototype` (`hold_chain_to_end`), which
    /// retire it at the write that breaks the listing. `None` where a reader table is full.
    fn listed_valid_memo(&mut self, shape: ShapeId, prototype: Value) -> Option<u64> {
        let current = self.shape.for_in.own_keys.as_ref()?.with(|listed| {
            listed
                .valid
                .borrow()
                .as_ref()
                .filter(|valid| valid.is_set())
                .map(Valid::memo)
        });
        if let Some(memo) = current.flatten() {
            return Some(memo);
        }
        let valid = Valid::hold(|dependent| {
            let code: Rc<dyn DependentCode> = dependent.clone();
            self.heap.record_shape(shape).is_some_and(|stamp| {
                crate::code_dependencies::subscribe_stamps(&[stamp], &code)
            })
                && subscribe(space::FOR_IN_GC, 0, &code)
                && self.hold_chain_to_end(prototype, dependent)
        })?;
        let memo = valid.memo();
        self.shape.for_in.own_keys.as_ref()?.with(|listed| {
            *listed.valid.borrow_mut() = Some(valid);
        });
        Some(memo)
    }

    /// Takes the spared state of a finished loop, if its record no collection has passed since
    /// `epoch`. A loop that was the active one stops being it.
    fn take_spared_state(&mut self, epoch: u64) -> Option<Value> {
        let (state, _) = self
            .shape
            .for_in
            .spare_state
            .take()
            .filter(|&(_, spared)| spared == epoch)?;
        if self
            .shape
            .for_in
            .active
            .is_some_and(|active| active.state == state)
        {
            self.shape.for_in.active = None;
        }
        Some(state)
    }

    /// The next key of the for-in `state` that is still an enumerable property of its
    /// object, past any deleted or made non-enumerable since the snapshot
    /// (EnumerateObjectProperties); `None` once the snapshot is exhausted.
    pub(in crate::vm) fn for_in_next(
        &mut self,
        p: &ResidualProgram,
        state: Value,
    ) -> Result<Option<Value>, JsError> {
        if let Some(step) = self.for_in_step_listed(state) {
            return Ok(step);
        }
        while let Some((object, keys, key, cursor)) = self.for_in_peek(state) {
            self.for_in_advance(state, cursor);
            let root = self.heap.root(key);
            let enumerable = self.for_in_key_is_enumerable(p, object, keys, key);
            let key = self.heap.root_value(root).expect("rooted for-in key");
            self.heap.release_root(root);
            if enumerable? {
                return Ok(Some(key));
            }
        }
        self.shape.for_in.spare_state = Some((state, self.heap.collection_epoch()));
        Ok(None)
    }

    /// The step of the loop over `state` that needs no lookup: `Some(None)` once its snapshot
    /// is exhausted, `Some(Some(key))` for the next key of a snapshot that is current
    /// (`for_in_snapshot_current`), whose keys are all still own enumerable properties; `None`
    /// where each key needs its enumerability checked (`for_in_next`), which may reach a
    /// proxy's traps.
    #[inline(always)]
    pub fn for_in_step_listed(&mut self, state: Value) -> Option<Option<Value>> {
        if let Some(key) = self.for_in_staged_step(state) {
            return Some(Some(key));
        }
        let Some((object, _, key, cursor)) = self.for_in_peek(state) else {
            self.shape.for_in.spare_state = Some((state, self.heap.collection_epoch()));
            return Some(None);
        };
        if !self.for_in_snapshot_current(object, state) {
            return None;
        }
        self.for_in_advance(state, cursor);
        if let Some(held) = self.shape.for_in.own_keys.as_ref() {
            held.with(|listed| listed.stepped.set(Some((key, cursor))));
        }
        Some(Some(key))
    }

    /// The step the staged row makes (`staged::iteration::for_in_next`) where the state's memo proves
    /// the object still has the snapshot's keys: its key, the cursor moved past it, with no lookup.
    /// `None` leaves the step to the walk, which a deleted or non-enumerable key, another kind of
    /// object and the last key's exhaustion take.
    #[inline(always)]
    fn for_in_staged_step(&self, state: Value) -> Option<Value> {
        concrete_for_in_next(&self.heap, state, crate::vm::for_in_valid::base())
    }

    /// The state's object, snapshot, key at the cursor and cursor; `None` past the last key.
    /// The loop becomes the active one (`ForInMemo::active`).
    #[inline(always)]
    fn for_in_peek(&mut self, state: Value) -> Option<(Value, Value, Value, usize)> {
        let cursor = self
            .heap
            .array(state)?
            .elements(self.heap.extras_arena())
            .get(self.heap.element_arena(), FOR_IN_CURSOR)?
            .as_int()?;
        let cursor = usize::try_from(cursor).ok()?;
        if let Some(active) = self
            .shape
            .for_in
            .active
            .filter(|active| active.state == state)
        {
            if cursor >= active.len {
                return None;
            }
            let key = self.heap.array(active.keys)?.elements(self.heap.extras_arena()).get(self.heap.element_arena(), cursor)?;
            return Some((active.object, active.keys, key, cursor));
        }
        self.for_in_activate(state, cursor)
    }

    /// `for_in_peek` of a loop that is not the active one, at `cursor`: its object and snapshot
    /// read from its state.
    #[cold]
    #[inline(never)]
    fn for_in_activate(
        &mut self,
        state: Value,
        cursor: usize,
    ) -> Option<(Value, Value, Value, usize)> {
        let elements = self.heap.array(state)?.elements(self.heap.extras_arena());
        let arena = self.heap.element_arena();
        let (object, keys) = (elements.get(arena, FOR_IN_OBJECT)?, elements.get(arena, FOR_IN_KEYS)?);
        let listed = self.heap.array(keys)?.elements(self.heap.extras_arena());
        let len = listed.len(self.heap.element_arena());
        let key = listed.get(self.heap.element_arena(), cursor)?;
        self.shape.for_in.active = Some(ActiveForIn {
            state,
            object,
            keys,
            len,
        });
        Some((object, keys, key, cursor))
    }

    /// Forgets the active loop, whose words a collection may move or free.
    pub(in crate::vm) fn for_in_forget_active(&mut self) {
        self.shape.for_in.active = None;
    }

    fn for_in_store_cursor(&mut self, state: Value, cursor: usize) {
        let next = Value::integer(i32::try_from(cursor).expect("for-in snapshot fits an index"));
        let Some(mut edge) = self.heap.unlogged_array_mutation(state, next) else {
            return;
        };
        if !edge.replace_array_element_in_place(FOR_IN_CURSOR, next) {
            edge.write_element(FOR_IN_CURSOR, next);
        }
    }

    /// Moves the state's cursor past `cursor`.
    #[inline(always)]
    fn for_in_advance(&mut self, state: Value, cursor: usize) {
        self.for_in_store_cursor(state, cursor + 1);
    }

    /// Whether the memo of `state` still holds (`vm::for_in_valid`): its listed snapshot is current for `object`,
    /// whose keys are then each still an own enumerable property, as a step asks, without a lookup. `object` must
    /// store no attributes beside its shape.
    #[inline(always)]
    fn for_in_snapshot_current(&self, object: Value, state: Value) -> bool {
        let memo = self.heap.array(state).and_then(|array| {
            array
                .elements(self.heap.extras_arena())
                .get(self.heap.element_arena(), FOR_IN_VALID)
        });
        memo.is_some_and(|memo| for_in_valid::holds(memo.to_bits()))
            && self
                .object_data(object)
                .is_some_and(|data| !data.has_side_descriptors(self.heap.extras_arena()))
    }

    /// `object` as an ordinary object whose own keys and attributes its shape alone decides:
    /// indexed storage can differ between receivers of the same shape.
    #[inline(always)]
    fn shape_keyed_object(&self, object: Value) -> Option<&Object> {
        self.heap.ordinary_object(object).filter(|data| {
            !data.holds_index_keys(self.heap.extras_arena(), self.heap.element_arena())
                && !data.has_side_descriptors(self.heap.extras_arena())
                && !data.is_module_namespace(self.heap.extras_arena())
                && self.heap.object_boxed_primitive(object).is_none()
                && self.heap.object_deferred_module(object).is_none()
        })
    }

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
    #[inline(always)]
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
    #[inline(always)]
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
    #[inline(always)]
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
