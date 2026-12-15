//! The element rows on the concrete stage, against the heap's own array model.

use super::element_rows::concrete_record_replace;
use super::elements::concrete_record_element;
use super::test_frame::{Hooks, TestFrame};
use super::test_words::{ANSWER, READ, WRITE};
use super::*;
use crate::Value;
use crate::heap::mutation::Integrity;
use crate::heap::{Heap, Object};
use crate::staged::tests::ArenaInterpreter as Concrete;
use crate::typed_ir::Type;


/// An array of `elements` in `heap`, and a probe frame holding it in register 0 and `key` in 1.
fn array_of(heap: &mut Heap, elements: &[Value]) -> Value {
    let backing = crate::heap::ArrayElements::from_slice(&mut heap.element_arena, elements);
    heap.alloc_new_array(Object::new(Value::NULL), backing)
}

/// A frame over `registers` whose element callouts answer over the heap's array records, with
/// the property callouts on (their host answers are logged) and the store gate open.
fn probe(heap: &Heap, registers: [Value; 3], fact: Type) -> TestFrame<'static> {
    let records = heap.array_record_base().map_or(0, |base| base as u64);
    TestFrame::with(
        registers.map(Value::to_bits).to_vec(),
        Hooks {
            records: Some(records),
            value_type: Some(fact),
            host: true,
            store_gate: true,
            ..Default::default()
        },
    )
}

/// The row `operation` run on the concrete stage over `frame`.
fn run(frame: &mut TestFrame<'_>, operation: Operation<u64, ()>) -> Option<Value> {
    match step(&mut Concrete::new(std::ptr::null()), frame, operation) {
        Step::Value(word) => Some(Value::from_bits(word)),
        Step::Unresolved => None,
        Step::Control(_) => unreachable!("an element access transfers no control"),
    }
}

#[test]
fn a_read_takes_a_present_element_and_the_host_for_a_hole_or_an_index_past_the_backing() {
    let mut heap = Heap::new();
    let array = array_of(
        &mut heap,
        &[Value::integer(5), Value::DELETED, Value::number(1.5)],
    );
    for (key, expected, host) in [
        (0, Value::integer(5), false),
        (2, Value::number(1.5), false),
        (1, Value::from_bits(ANSWER), true),
        (3, Value::from_bits(ANSWER), true),
    ] {
        let mut frame = probe([array, Value::integer(key), Value::UNDEFINED], Type::ANY);
        assert_eq!(run(&heap, &mut frame, READ), Some(expected), "index {key}");
        assert_eq!(frame.log.contains(&"index_get_host"), host, "index {key}");
    }
}

#[test]
fn a_read_leaves_for_a_base_that_is_no_array_and_a_key_that_is_no_int32() {
    let mut heap = Heap::new();
    let array = array_of(&mut heap, &[Value::integer(5)]);
    let mut frame = probe(
        [Value::integer(1), Value::integer(0), Value::UNDEFINED],
        Type::ANY,
    );
    assert_eq!(run(&heap, &mut frame, READ), None, "a primitive base");
    let mut frame = probe([array, Value::number(0.5), Value::UNDEFINED], Type::ANY);
    assert_eq!(run(&heap, &mut frame, READ), None, "a fractional key");
    assert!(
        frame.log.is_empty(),
        "the host read follows a hole or an index past the backing only"
    );
}

#[test]
fn a_store_replaces_a_present_element_in_place_and_leaves_the_rest() {
    let mut heap = Heap::new();
    let array = array_of(&mut heap, &[Value::integer(5), Value::DELETED]);
    let mut frame = probe([array, Value::integer(0), Value::number(2.5)], Type::NUMBER);
    // Without a live storage proof the store leaves for the general step.
    assert_eq!(run(&heap, &mut frame, WRITE), None);
    let _scope = crate::heap::LaneProofScope::enter();
    let mut proofs = Box::new(crate::heap::ArrayStorageProofs::new());
    assert!(heap.prove_array_storage(&mut proofs, 0, array));
    let span = writable_span(&heap, &proofs, array);
    frame.span = Some(span);
    assert_eq!(run(&heap, &mut frame, WRITE), Some(Value::number(2.5)));
    assert!(frame.log.is_empty());
    assert_eq!(
        heap.array(array)
            .unwrap()
            .elements(&heap.extras_arena)
            .get(&heap.element_arena, 0),
        Some(Value::number(2.5))
    );
    for (key, fact, value) in [
        (1, Type::NUMBER, Value::number(1.0)),
        (2, Type::NUMBER, Value::number(1.0)),
        (0, Type::ANY, array),
    ] {
        let mut frame = probe([array, Value::integer(key), value], fact);
        frame.span = Some(span);
        assert_eq!(
            run(&heap, &mut frame, WRITE),
            None,
            "index {key}: a hole, an index past the backing or a value that needs the barrier \
             leaves where the frame holds no index-free chain proof"
        );
    }
}

fn assert_no_array_element(heap: &Heap) {
    assert_eq!(
        concrete_record_element(heap, Value::integer(0), 0),
        None,
        "no array"
    );
}

#[test]
fn the_frameless_arms_are_the_rows_dense_arms() {
    let mut heap = Heap::new();
    let array = array_of(&mut heap, &[Value::integer(5), Value::DELETED]);
    assert_eq!(
        concrete_record_element(&heap, array, 0),
        Some(Value::integer(5))
    );
    assert_eq!(concrete_record_element(&heap, array, 1), None, "a hole");
    assert_eq!(
        concrete_record_element(&heap, array, 2),
        None,
        "past the backing"
    );
    assert_no_array_element(&heap);
    assert!(concrete_record_replace(
        &mut heap,
        array,
        0,
        Value::number(0.5)
    ));
    assert!(
        !concrete_record_replace(&mut heap, array, 1, Value::integer(1)),
        "a hole is the store's to add"
    );
    heap.object_mutation(array)
        .unwrap()
        .set_integrity(Integrity::Frozen(true));
    assert!(
        !concrete_record_replace(&mut heap, array, 0, Value::integer(1)),
        "a frozen array"
    );
    assert_eq!(
        concrete_record_element(&heap, array, 0),
        Some(Value::number(0.5))
    );
}

#[test]
fn the_element_instructions_decode_to_their_rows() {
    use crate::bytecode::{Op, WideInstruction};
    let read = WideInstruction::new(Op::GetIndex, 3, 4, 5, 0);
    assert!(
        Operation::<u64, ()>::decode(read, crate::staged::DecodeContext::EMPTY)
            .and_then(Operation::as_element_read)
            .is_some_and(|r| r.base == 4 && r.key.register_index() == Some(5))
    );
    let write = WideInstruction::new(Op::SetIndex, 3, 4, 5, 0);
    assert!(
        Operation::<u64, ()>::decode(write, crate::staged::DecodeContext::EMPTY)
            .and_then(Operation::as_element_write)
            .is_some_and(|w| w.value == 3 && w.base == 4 && w.key == 5 && !w.strict)
    );
}

#[test]
fn a_span_adds_at_the_live_length_under_one_gate_and_a_live_chain() {
    use crate::heap::{ArrayElements, ArrayStorageProofs, LaneProofScope};
    let mut heap = Heap::new();
    let proto = heap.alloc_object(Object::new(Value::NULL));
    let mut backing = ArrayElements::from_slice(&mut heap.element_arena, &[Value::integer(1)]);
    backing
        .make_mut(&mut heap.element_arena)
        .reserve(&mut heap.element_arena, 4);
    let array = heap.alloc_fresh_array(proto, backing);
    let mut proofs = Box::new(ArrayStorageProofs::new());
    let _scope = LaneProofScope::enter();
    assert!(heap.prove_array_storage(&mut proofs, 0, array));
    let value = Value::number(1.5);
    let mut frame = probe(&heap, [array, Value::integer(1), value], Type::ANY);
    frame.hooks.span = Some(elements::DenseView {
        values: values.as_ptr() as u64,
        length: length as u64,
        origin: Some(origin.into()),
        double: None,
        uncounted: false,
        within: false,
        packed: false,
    });
    frame.hooks.chain = Some(Object::new(proto).proto_link().bits().into());
    assert_eq!(run(&mut frame, WRITE), Some(value));
    assert_eq!(frame.log, ["gate"]);
    frame.registers[1] = Value::integer(2).to_bits();
    assert_eq!(run(&mut frame, WRITE), Some(value));
    frame.registers[1] = Value::integer(3).to_bits();
    frame.hooks.chain = Some(0);
    assert_eq!(run(&mut frame, WRITE), None);
    assert_eq!(heap.array(array).unwrap().elements().len(), 3);
}
