//! The fast arms of the key and iterator opcodes over a register frame: what a register's own
//! word proves, so a tier that holds it pays no call. Where the word does not prove it the
//! operation leaves at the miss edge, and the full operation (`Vm::value_step`,
//! `Vm::require_iterator_result`) decides: the interpreter runs the fast arm first on
//! `Concrete` (`dispatch_fast::lane_frame`), the b-jit runs it as a stencil row ahead of the
//! helper step that is its slow arm.

use super::region::Region;
use crate::staged::ArenaStage;
use super::{Frame, Stage, Step, elements, entry, value};
use crate::bytecode::Register;
use crate::heap::NATIVE_OBJECT_LAYOUT as OBJECT;
use quench_facts::for_in::OFFSET_MASK;

/// Continue where register `register` holds an object, which `RequireIteratorResult` accepts: a
/// direct object or array record by its own word, else any other object kind the frame's
/// `object_like` answers (the VM's `is_object_like`). Any other value, a primitive, leaves at `miss`
/// and the general step throws.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn require_iterator_result<S: Stage, F: Frame<S>>(
    stage: &mut S,
    frame: &mut F,
    register: Register,
    _miss: S::Miss,
) -> Step<S::Word, F::Control> {
    let word = frame.tagged(stage, register);
    let object = value::is_kind(stage, word, value::Kind::DirectObject);
    let array = value::is_kind(stage, word, value::Kind::DirectArray);
    let record = stage.any(object, array);
    // The object test of the other arm reads the word's heap cell.
    stage.heap_read();
    match stage.choose_leaving(
        record,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |_| Some(word),
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| frame.object_like(stage, word).map(|()| word),
    ) {
        Some(word) => Step::Value(word),
        None => Step::Unresolved,
    }
}

/// The elements of a for-in state (`Vm::for_in_state`), a private array the loop steps: the object
/// whose keys were listed, the snapshot array of those keys and the cursor, the int index of the
/// key the next step reads; then the memo, the snapshot's valid slot (`vm::for_in_valid`),
/// current while the object still has the listed shape and no collection has finished since; last, the
/// array of each snapshot key's slot in the listed shape (an int, or `undefined` for a key no slot
/// read answers: an index key, or any key of a shape with accessors), or `undefined` where the keys
/// came from the general walk. The flag is cleared by the write that breaks the listing, so a step
/// reads it and compares nothing; a state with no memo names `FOR_IN_NO_MEMO`.
pub(crate) const FOR_IN_OBJECT: usize = 0;
pub(crate) const FOR_IN_KEYS: usize = 1;
pub(crate) const FOR_IN_CURSOR: usize = 2;
pub(crate) const FOR_IN_VALID: usize = 3;
pub(crate) const FOR_IN_SLOTS: usize = 4;
pub(crate) const FOR_IN_STATE_LEN: usize = 5;
/// The memo of a state whose keys came from the general walk: slot 0, whose flag is never set.
pub(crate) const FOR_IN_NO_MEMO: u64 = 0;

/// The word of element `index` of a for-in state whose first value `values` addresses.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn state_word<S: Stage>(stage: &mut S, values: S::Word, index: usize) -> S::Word {
    stage.load_u64(
        Region::Elements.mutable(),
        values,
        (index * std::mem::size_of::<crate::Value>()) as i32,
    )
}

/// The backing of the private array `word` of a state (its snapshot, `FOR_IN_KEYS`, or once
/// `current_state` proved the memo, its slots, `FOR_IN_SLOTS`): only `Vm::for_in_state` stores
/// those words, always a direct array no script reaches, so only the record's encoding is
/// still a question (`elements::array_backing` without its value test).
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn private_backing<S: ArenaStage>(
    stage: &mut S,
    word: S::Word,
    miss: S::Miss,
) -> Option<elements::Backing<S::Word>> {
    let record = elements::array_record(stage, word);
    let backing = elements::record_backing(stage, record, miss)?;
    let encoded = stage.ugt_imm(backing.length, u64::from(!crate::heap::LEN_FLAGS_MASK));
    let wide = stage.not(encoded);
    stage.guard(wide, miss)?;
    Some(backing)
}

/// The flag of the state's memo proves the state's snapshot whole and current: the object it lists still has the
/// shape it listed and no collection has finished since (`vm::for_in_valid`), each cleared by the write that breaks
/// it. A step that writes the cursor (`WRITE`) also proves the state's backing its own (`writable_backing`); a read
/// of the state needs no such proof.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn current_state<S: ArenaStage, const WRITE: bool>(
    stage: &mut S,
    state: S::Word,
    flags: S::Word,
    miss: S::Miss,
) -> Option<elements::Backing<S::Word>> {
    let backing = elements::array_backing(stage, state, miss)?;
    if WRITE {
        elements::writable_backing(stage, backing, miss)?;
    }
    let length = stage.constant(FOR_IN_STATE_LEN as u64);
    let short = stage.ult(backing.length, length);
    let whole = stage.not(short);
    stage.guard(whole, miss)?;
    valid_flag(stage, flags, backing.values, miss)?;
    let object = state_word(stage, backing.values, FOR_IN_OBJECT);
    let (_, record) = super::object::direct_object_record(stage, object, miss)?;
    let payload = stage.load_u64(
        Region::Payload.mutable(),
        record,
        OBJECT.payload_offset as i32,
    );
    let plain = super::object::plain_payload(stage, payload);
    stage.guard(plain, miss)?;
    Some(backing)
}

/// Proves the state's memo current: the word at its memo's offset (`FOR_IN_VALID`) in the flags table at `flags` is
/// the memo itself, so the owner has not retired the slot since it opened it (`vm::for_in_valid`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn valid_flag<S: Stage>(stage: &mut S, flags: S::Word, values: S::Word, miss: S::Miss) -> Option<()> {
    let memo = state_word(stage, values, FOR_IN_VALID);
    let offset = stage.and_imm(memo, OFFSET_MASK);
    let address = stage.add(flags, offset);
    let live = stage.load_u64(Region::HeapMeta.mutable(), address, 0);
    super::guard::same_word(stage, live, memo, miss)
}

/// The next key of the for-in `state` (a direct array among the array records) where its
/// memo proves the object, a direct plain object among the object records, still has the
/// snapshot's keys: the state is a writable dense array of its own, the memo's flag is set in the flags
/// table at `flags`, and the cursor, an int word, names a key. The key is the answer and
/// the cursor moves past it (an int in place, `elements::replace_element`); `None` (leaving at `miss`,
/// before any write) otherwise, where the full step decides: any other object, a deleted or
/// non-enumerable key, and an exhausted snapshot, which jumps.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn for_in_next<S: ArenaStage>(
    stage: &mut S,
    state: S::Word,
    flags: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let backing = current_state::<S, true>(stage, state, flags, miss)?;
    let cursor = state_word(stage, backing.values, FOR_IN_CURSOR);
    let index = value::int_payload(stage, cursor);
    let wide = stage.ugt_imm(index, u64::from(u32::MAX));
    let narrow = stage.not(wide);
    stage.guard(narrow, miss)?;
    let keys = state_word(stage, backing.values, FOR_IN_KEYS);
    let snapshot = private_backing(stage, keys, miss)?;
    let (_, key) = elements::dense_element(stage, snapshot.values, snapshot.length, index, miss)?;
    let next = stage.add_imm(cursor, 1u32);
    let address = stage.add_imm(
        backing.values,
        (FOR_IN_CURSOR * std::mem::size_of::<crate::Value>()) as u64,
    );
    elements::replace_element(stage, backing.values, address, cursor, next);
    Some(key)
}

/// `base[key]` in the body of the for-in `state` (`Op::GetEnumerated`), where `base` is the object
/// the loop lists and `key` the key its last step yielded: the state's memo flag proves `base` still
/// has the listed shape (`current_state`), and the key's listed slot (`FOR_IN_SLOTS`) holds its
/// value, a data property, read at that run-time slot (`object::read_slot_at`), as V8 loads a
/// property with an enumerated key. Any other `base` or `key`, a key without a slot, and an
/// object whose values extras displaced or a narrow run on a specializer's residual leave at
/// `miss`, where the general element read decides.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn for_in_keyed_get<S: ArenaStage>(
    stage: &mut S,
    state: S::Word,
    base: S::Word,
    key: S::Word,
    flags: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let backing = current_state::<S, false>(stage, state, flags, miss)?;
    let object = state_word(stage, backing.values, FOR_IN_OBJECT);
    super::guard::same_word(stage, object, base, miss)?;
    let index = listed_index(stage, backing.values, miss)?;
    let slot = listed_slot(stage, backing.values, (index, key), miss)?;
    for_in_own_read(stage, base, slot, miss)
}

/// The index of the listed key the cursor names: the cursor already names the key after the one the last
/// step yielded, and an index past the `u32` range leaves at `miss`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn listed_index<S: Stage>(stage: &mut S, values: S::Word, miss: S::Miss) -> Option<S::Word> {
    let cursor = state_word(stage, values, FOR_IN_CURSOR);
    let index = value::int_cursor_index(stage, cursor);
    let wide = stage.ugt_imm(index, u64::from(u32::MAX));
    let narrow = stage.not(wide);
    stage.guard(narrow, miss)?;
    Some(index)
}

/// The narrow slot of the listed key `key` at `index`: the key table (`FOR_IN_KEYS`) must list `key` there, and
/// the slot table (`FOR_IN_SLOTS`) gives its run-time slot, which a narrow run leaves at `miss` past its range.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn listed_slot<S: ArenaStage>(
    stage: &mut S,
    values: S::Word,
    (index, key): (S::Word, S::Word),
    miss: S::Miss,
) -> Option<S::Word> {
    let keys = state_word(stage, values, FOR_IN_KEYS);
    let snapshot = private_backing(stage, keys, miss)?;
    let (_, listed) =
        elements::dense_element(stage, snapshot.values, snapshot.length, index, miss)?;
    super::guard::same_word(stage, listed, key, miss)?;
    let slots = state_word(stage, values, FOR_IN_SLOTS);
    let slots = private_backing(stage, slots, miss)?;
    let (_, slot) = elements::dense_element(stage, slots.values, slots.length, index, miss)?;
    let slot = value::int_payload(stage, slot);
    let wide = stage.ugt_imm(slot, u64::from(u16::MAX));
    let narrow = stage.not(wide);
    stage.guard(narrow, miss)?;
    Some(slot)
}

/// The value at the narrow `slot` of the record `base` names among the object records, read through its own layout.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn for_in_own_read<S: ArenaStage>(
    stage: &mut S,
    base: S::Word,
    slot: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let (_, record) = entry::direct_record(stage, base, miss)?;
    let inline = super::object::inline_storage(stage, record);
    let layout = super::object::own_layout(
        stage,
        record,
        inline,
        super::object::Form::Either,
        0,
        super::object::PackedAccess::Reload,
        miss,
    )?;
    Some(super::object::read_slot_at(
        stage,
        layout,
        slot,
        crate::typed_ir::Rep::Tagged,
    ))
}

/// The interpreter's reading of `for_in_next`: the key the step over `state` yields, among the array
/// records and object records, with its flags at `flags`; `None` leaves the
/// step to the VM's full one, which also advances nothing the row did not.
#[cfg_attr(not(quench_unoptimized), inline(always))]
#[cfg(not(stencil_build))]
pub(crate) fn concrete_for_in_next(
    heap: &crate::heap::Heap,
    state: crate::Value,
    flags: u64,
) -> Option<crate::Value> {
    let mut stage = super::Concrete::reading(heap);
    for_in_next(&mut stage, state.to_bits(), flags, ())
    .map(crate::Value::from_bits)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Value;
    use crate::heap::{ArrayElements, Heap, Object};
    use crate::vm::for_in_valid::{Valid, base};

    /// A heap with a plain object of two properties and the snapshot array of its two keys.
    fn listed() -> (Heap, Value, Value) {
        let mut heap = Heap::new();
        let object = heap.alloc_object(Object::new(Value::NULL));
        heap.register_property_shape(1, 1, None);
        heap.register_property_shape(2, 2, Some((1, 1)));
        heap.property_add(object, Value::integer(1), 1);
        heap.property_add(object, Value::integer(2), 2);
        let snapshot = ArrayElements::from_slice(
            &mut heap.element_arena,
            &[Value::integer(10), Value::integer(20)],
        );
        let keys = heap.alloc_fresh_array(Value::NULL, snapshot);
        (heap, object, keys)
    }

    fn state(heap: &mut Heap, (object, keys): (Value, Value), slot: u64) -> Value {
        let elements = [
            object,
            keys,
            Value::integer(0),
            Value::from_bits(slot),
            Value::UNDEFINED,
        ];
        let backing = ArrayElements::from_slice(&mut heap.element_arena, &elements);
        heap.alloc_fresh_array(Value::NULL, backing)
    }

    fn step(heap: &Heap, state: Value) -> Option<Value> {
        concrete_for_in_next(heap, state, base())
    }

    fn cursor(heap: &Heap, state: Value) -> Value {
        let heap_elements = heap.array(state).expect("a state").elements(&heap.extras_arena);
        heap_elements
            .get(&heap.element_arena, FOR_IN_CURSOR)
            .expect("the cursor")
    }

    /// A state whose flag is set yields its keys in order and moves its cursor; at the end of the snapshot the row
    /// leaves for the full step, which jumps.
    #[test]
    fn a_state_whose_flag_is_set_steps_through_its_keys() {
        let (mut heap, object, keys) = listed();
        let valid = Valid::hold(|_| true).expect("a slot");
        let state = state(&mut heap, (object, keys), valid.memo());
        assert_eq!(step(&heap, state), Some(Value::integer(10)));
        assert_eq!(cursor(&heap, state), Value::integer(1));
        assert_eq!(step(&heap, state), Some(Value::integer(20)));
        assert_eq!(step(&heap, state), None, "the snapshot is exhausted");
        assert_eq!(
            cursor(&heap, state),
            Value::integer(2),
            "a leave moves nothing"
        );
    }

    /// A state whose flag is cleared, or that has no memo, or whose object keeps keys outside its shape, leaves
    /// before its cursor moves.
    #[test]
    fn a_state_whose_flag_is_clear_leaves_before_writing() {
        let (mut heap, object, keys) = listed();
        let held = Valid::hold(|_| true).expect("a slot");
        let stale = state(&mut heap, (object, keys), held.memo());
        drop(held);
        assert_eq!(step(&heap, stale), None, "the listing's write cleared the flag");
        let unmemoed = state(&mut heap, (object, keys), FOR_IN_NO_MEMO);
        assert_eq!(
            step(&heap, unmemoed),
            None,
            "the keys came from the general walk"
        );
        let prototype_held = Valid::hold(|_| true).expect("a slot");
        heap.object_mutation(object)
            .expect("an object")
            .mark_as_prototype();
        let prototype = state(&mut heap, (object, keys), prototype_held.memo());
        assert_eq!(
            step(&heap, prototype),
            None,
            "an object with extras keeps keys outside its shape"
        );
        for state in [stale, unmemoed, prototype] {
            assert_eq!(cursor(&heap, state), Value::integer(0));
        }
    }

    /// A slot whose owner dropped it and that a new owner reopened leaves the state that named it invalid: the
    /// reopened slot's memo is a new generation.
    #[test]
    fn a_reused_slot_does_not_validate_a_stale_state() {
        let (mut heap, object, keys) = listed();
        let held = Valid::hold(|_| true).expect("a slot");
        let stale = state(&mut heap, (object, keys), held.memo());
        drop(held);
        let reused = Valid::hold(|_| true).expect("a slot");
        assert_eq!(step(&heap, stale), None, "the stale memo names a retired generation");
        let fresh = state(&mut heap, (object, keys), reused.memo());
        assert_eq!(step(&heap, fresh), Some(Value::integer(10)));
    }
}
