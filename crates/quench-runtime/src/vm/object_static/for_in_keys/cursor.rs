//! The cursor of a for-in loop: its start, its steps over the key snapshot and its memo reuse.
use super::*;
use crate::code_dependencies::{DependentCode, space, subscribe};
use crate::staged::iteration::{
    FOR_IN_CURSOR, FOR_IN_KEYS, FOR_IN_NO_MEMO, FOR_IN_OBJECT, FOR_IN_SLOTS, FOR_IN_STATE_LEN,
    FOR_IN_VALID, concrete_for_in_next,
};
use std::rc::Rc;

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
    pub(super) fn for_in_state(&mut self, object: Value, keys: Value) -> Value {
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
    pub(super) fn for_in_state_record(&mut self, object: Value, keys: Value) -> Value {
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
    pub(super) fn for_in_memo(&mut self, object: Value, keys: Value) -> Option<(u64, Value)> {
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
    pub(super) fn listed_valid_memo(&mut self, shape: ShapeId, prototype: Value) -> Option<u64> {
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
    pub(super) fn take_spared_state(&mut self, epoch: u64) -> Option<Value> {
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
    #[cfg_attr(not(quench_unoptimized), inline(always))]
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
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn for_in_staged_step(&self, state: Value) -> Option<Value> {
        concrete_for_in_next(&self.heap, state, crate::vm::for_in_valid::base())
    }

    /// The state's object, snapshot, key at the cursor and cursor; `None` past the last key.
    /// The loop becomes the active one (`ForInMemo::active`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn for_in_peek(&mut self, state: Value) -> Option<(Value, Value, Value, usize)> {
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
    pub(super) fn for_in_activate(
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

    pub(super) fn for_in_store_cursor(&mut self, state: Value, cursor: usize) {
        let next = Value::integer(i32::try_from(cursor).expect("for-in snapshot fits an index"));
        let Some(mut edge) = self.heap.unlogged_array_mutation(state, next) else {
            return;
        };
        if !edge.replace_array_element_in_place(FOR_IN_CURSOR, next) {
            edge.write_element(FOR_IN_CURSOR, next);
        }
    }

    /// Moves the state's cursor past `cursor`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn for_in_advance(&mut self, state: Value, cursor: usize) {
        self.for_in_store_cursor(state, cursor + 1);
    }

    /// Whether the memo of `state` still holds (`vm::for_in_valid`): its listed snapshot is current for `object`,
    /// whose keys are then each still an own enumerable property, as a step asks, without a lookup. `object` must
    /// store no attributes beside its shape.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn for_in_snapshot_current(&self, object: Value, state: Value) -> bool {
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
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn shape_keyed_object(&self, object: Value) -> Option<&Object> {
        self.heap.ordinary_object(object).filter(|data| {
            !data.holds_index_keys(self.heap.extras_arena(), self.heap.element_arena())
                && !data.has_side_descriptors(self.heap.extras_arena())
                && !data.is_module_namespace(self.heap.extras_arena())
                && self.heap.object_boxed_primitive(object).is_none()
                && self.heap.object_deferred_module(object).is_none()
        })
    }
}
