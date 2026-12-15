//! The element rows on the concrete stage, against the heap's own array model.

use super::element_rows::concrete_record_replace;
use super::elements::concrete_record_element;
use super::test_words::{ANSWER, READ, WRITE};
use super::*;
use crate::Value;
use crate::heap::mutation::Integrity;
use crate::heap::{Heap, Object};
use crate::staged::tests::ArenaInterpreter as Concrete;
use crate::typed_ir::Type;
use quench_facts::fact_edge::{EdgeEvent, FactEdge};

/// A frame over a few registers and the heap's array records, whose host paths log their name.
struct Probe {
    stage: Concrete,
    registers: Vec<u64>,
    chain: Option<u64>,
    span: Option<elements::DenseView<u64>>,
    fact: Type,
    log: Vec<&'static str>,
}

impl Frame<Concrete> for Probe {
    type Fact = ();
    type Control = Edge;
    fn fact(&self, _register: Register) {}
    fn read(&mut self, _stage: &mut Concrete, register: Register) -> u64 {
        self.registers[register.index()]
    }
    fn write(&mut self, _stage: &mut Concrete, register: Register, value: u64, _fact: ()) {
        self.registers[register.index()] = value;
    }
    fn this(&mut self, _stage: &mut Concrete) -> u64 {
        Value::DELETED.to_bits()
    }
    fn define_this(&mut self, _stage: &mut Concrete, _destination: Register, _this: u64) {}
    fn constant(&mut self, _stage: &mut Concrete, constant: Constant) -> (u64, ()) {
        (constant.value.to_bits(), ())
    }
    fn truthiness(&mut self, _stage: &mut Concrete, _register: Register) -> Option<bool> {
        None
    }
    fn branch(&mut self, _stage: &mut Concrete, condition: bool) -> Edge {
        if condition {
            Edge::Target
        } else {
            Edge::Following
        }
    }
    fn jump(&mut self, _stage: &mut Concrete) -> Edge {
        Edge::Target
    }
    fn boolean(&mut self, _stage: &mut Concrete, condition: bool) -> (u64, ()) {
        (Value::boolean(condition).to_bits(), ())
    }
}

impl GlobalFrame<Concrete> for Probe {}

impl EnvironmentFrame<Concrete> for Probe {}
impl crate::staged::HostStepFrame<Concrete> for Probe {}

impl PropertyFrame<Concrete> for Probe {
    type Plans = NoPlans;
    fn plans(&self) -> NoPlans {
        NoPlans
    }
    fn value_fact(&self, _register: Register) -> Type {
        self.fact
    }
    fn index_get_host(
        &mut self,
        _stage: &mut Concrete,
        _base: u64,
        _key: u64,
        _miss: (),
    ) -> Option<u64> {
        self.log.push("index_get_host");
        Some(ANSWER)
    }
}

impl ElementFrame<Concrete> for Probe {
    fn array_records(&mut self, _stage: &mut Concrete) -> Option<()> {
        self.span.is_none().then_some(())
    }

    fn addition_records(&mut self, _stage: &mut Concrete) -> Option<()> {
        Some(())
    }

    fn rests_on_ordinary(&self) -> bool {
        self.chain.is_some()
    }

    fn index_free_chain(&mut self, _stage: &mut Concrete) -> Option<u64> {
        self.chain
    }

    fn proved_view(
        &mut self,
        _stage: &mut Concrete,
        _base: (Register, u64),
        _writable: bool,
    ) -> Option<elements::DenseView<u64>> {
        self.span
    }

    fn array_store_gate(&mut self, _: &mut Concrete, _: u64, value: u64, _: ()) -> Option<()> {
        self.log.push("gate");
        (!Value::from_bits(value).is_heap()).then_some(())
    }
}

impl crate::staged::CallFrame<Concrete> for Probe {}

impl crate::staged::AllocationFrame<Concrete> for Probe {}

impl ArithFrame<Concrete> for Probe {
    fn int_operand(
        &mut self,
        stage: &mut Concrete,
        operand: Operand,
        _miss: (),
    ) -> Option<crate::staged::Int32<u64>> {
        let value = Value::from_bits(self.read(stage, operand.register_index()?));
        Int32::checked(value, &FactEdge::at(EdgeEvent::Miss))
    }
    fn tagged_number_fact(&self) -> Option<()> {
        Some(())
    }
    fn int_result(&mut self, _: &mut Concrete, word: u64) -> u64 {
        Value::integer(word as i32).to_bits()
    }
    fn number_operand(
        &mut self,
        _stage: &mut Concrete,
        _operand: Operand,
        _miss: (),
    ) -> Option<crate::staged::Float64<u64>> {
        unreachable!("no numbers")
    }
    fn prove_number(
        &mut self,
        _stage: &mut Concrete,
        _register: Register,
        _miss: (),
    ) -> Option<()> {
        None
    }
    fn miss(&self) {}
    fn int_fact(&self) {}
    fn number_fact(&self) {}
}

impl NumericFrame<Concrete> for Probe {}

/// An array of `elements` in `heap`, and a probe frame holding it in register 0 and `key` in 1.
fn array_of(heap: &mut Heap, elements: &[Value]) -> Value {
    let backing = crate::heap::ArrayElements::from_slice(&mut heap.element_arena, elements);
    heap.alloc_new_array(Object::new(Value::NULL), backing)
}

fn probe(heap: &Heap, registers: [Value; 3], fact: Type) -> Probe {
    Probe {
        stage: Concrete::reading(heap),
        registers: registers.map(Value::to_bits).to_vec(),
        chain: None,
        span: None,
        fact,
        log: Vec::new(),
    }
}

/// The row `operation` run on the concrete stage over `frame`.
fn run(frame: &mut Probe, operation: Operation<u64, ()>) -> Option<Value> {
    let mut stage = frame.stage;
    match step(&mut stage, frame, operation) {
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
        let mut frame = probe(&heap, [array, Value::integer(key), Value::UNDEFINED], Type::ANY);
        assert_eq!(run(&mut frame, READ), Some(expected), "index {key}");
        assert_eq!(frame.log.contains(&"index_get_host"), host, "index {key}");
    }
}

#[test]
fn a_read_leaves_for_a_base_that_is_no_array_and_a_key_that_is_no_int32() {
    let mut heap = Heap::new();
    let array = array_of(&mut heap, &[Value::integer(5)]);
    let mut frame = probe(
        &heap,
        [Value::integer(1), Value::integer(0), Value::UNDEFINED],
        Type::ANY,
    );
    assert_eq!(run(&mut frame, READ), None, "a primitive base");
    let mut frame = probe(&heap, [array, Value::number(0.5), Value::UNDEFINED], Type::ANY);
    assert_eq!(run(&mut frame, READ), None, "a fractional key");
    assert!(
        frame.log.is_empty(),
        "the host read follows a hole or an index past the backing only"
    );
}

#[test]
fn a_store_replaces_a_present_element_in_place_and_leaves_the_rest() {
    let mut heap = Heap::new();
    let array = array_of(&mut heap, &[Value::integer(5), Value::DELETED]);
    let mut frame = probe(&heap, [array, Value::integer(0), Value::number(2.5)], Type::NUMBER);
    // Without a live storage proof the store leaves for the general step.
    assert_eq!(run(&mut frame, WRITE), None);
    let _scope = crate::heap::LaneProofScope::enter();
    let mut proofs = Box::new(crate::heap::ArrayStorageProofs::new());
    assert!(heap.prove_array_storage(&mut proofs, 0, array));
    let span = write_span(&proofs, array);
    frame.span = Some(span);
    assert_eq!(run(&mut frame, WRITE), Some(Value::number(2.5)));
    assert!(frame.log.is_empty());
    assert_eq!(
        heap.array(array)
            .unwrap()
            .elements(&heap.extras_arena)
            .get(&heap.element_arena, 0),
        Some(Value::number(2.5))
    );
    for (key, fact, value) in [
        (2, Type::NUMBER, Value::number(1.0)),
        (0, Type::ANY, array),
    ] {
        let mut frame = probe(&heap, [array, Value::integer(key), value], fact);
        frame.span = Some(span);
        assert_eq!(
            run(&mut frame, WRITE),
            None,
            "index {key}: beyond the backing or a value that needs the barrier"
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
            .is_some_and(|r| r.base == Register::from_raw(4) && r.key.register_index() == Some(Register::from_raw(5)))
    );
    let write = WideInstruction::new(Op::SetIndex, 3, 4, 5, 0);
    assert!(
        Operation::<u64, ()>::decode(write, crate::staged::DecodeContext::EMPTY)
            .and_then(Operation::as_element_write)
            .is_some_and(|w| w.value == Register::from_raw(3) && w.base == Register::from_raw(4) && w.key == Register::from_raw(5) && !w.strict)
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
    frame.span = Some(write_span(&proofs, array));
    frame.chain = Some(Object::new(proto).proto_link().bits().into());
    assert_eq!(run(&mut frame, WRITE), Some(value));
    assert_eq!(frame.log, ["gate"]);
    frame.registers[1] = Value::integer(2).to_bits();
    assert_eq!(run(&mut frame, WRITE), Some(value));
    frame.registers[1] = Value::integer(3).to_bits();
    frame.chain = Some(0);
    assert_eq!(run(&mut frame, WRITE), None);
    let elements = heap.array(array).unwrap().elements(&heap.extras_arena);
    assert_eq!(elements.len(&heap.element_arena), 3);
}

fn write_span(proofs: &crate::heap::ArrayStorageProofs, array: Value) -> elements::DenseView<u64> {
    let (values, length, origin) = proofs.span(0, array, true).unwrap();
    elements::DenseView {
        values: values.as_ptr() as u64,
        length: length as u64,
        origin: Some(origin.into()),
        double: None,
        uncounted: false,
        within: false,
        packed: false,
    }
}

#[test]
fn a_span_checks_lookup_only_for_holes_and_observes_chain_retirement() {
    use crate::heap::{ArrayStorageProofs, LaneProofScope};
    let mut heap = Heap::new();
    let proto = heap.alloc_object(Object::new(Value::NULL));
    let backing = crate::heap::ArrayElements::from_slice(
        &mut heap.element_arena,
        &[Value::TRUE, Value::DELETED, Value::DELETED],
    );
    let array = heap.alloc_fresh_array(proto, backing);
    let mut proofs = Box::new(ArrayStorageProofs::new());
    let _scope = LaneProofScope::enter();
    assert!(heap.prove_array_storage(&mut proofs, 0, array));
    let mut frame = probe(&heap, [array, Value::integer(1), Value::FALSE], Type::ANY);
    frame.span = Some(write_span(&proofs, array));
    frame.chain = Some(Object::new(proto).proto_link().bits().into());
    assert_eq!(run(&mut frame, WRITE), Some(Value::FALSE));
    assert_eq!(frame.log, ["gate"]);
    frame.chain = Some(0);
    frame.registers[2] = Value::integer(17).to_bits();
    assert_eq!(run(&mut frame, WRITE), Some(Value::integer(17)));
    frame.registers[1] = Value::integer(2).to_bits();
    assert_eq!(run(&mut frame, WRITE), None);
    assert_eq!(concrete_record_element(&heap, array, 1), Some(Value::integer(17)));
    assert_eq!(concrete_record_element(&heap, array, 2), None);
}

#[test]
fn nonextensible_span_replaces_without_filling() {
    use crate::heap::{ArrayStorageProofs, LaneProofScope};
    let mut heap = Heap::new();
    let array = array_of(&mut heap, &[Value::TRUE, Value::DELETED]);
    heap.set_object_extensible(array, false).unwrap();
    let mut proofs = Box::new(ArrayStorageProofs::new());
    let _scope = LaneProofScope::enter();
    assert!(heap.prove_array_storage(&mut proofs, 0, array));
    let mut frame = probe(&heap, [array, Value::integer(0), Value::FALSE], Type::ANY);
    frame.span = Some(write_span(&proofs, array));
    frame.chain = Some(0);
    assert_eq!(run(&mut frame, WRITE), Some(Value::FALSE));
    frame.registers[1] = Value::integer(1).to_bits();
    assert_eq!(run(&mut frame, WRITE), None);
    assert_eq!(concrete_record_element(&heap, array, 1), None);
}

#[test]
fn own_only_hole_needs_no_chain_source() {
    use crate::heap::{ArrayStorageProofs, LaneProofScope};
    let mut heap = Heap::new();
    let array = array_of(&mut heap, &[Value::TRUE, Value::DELETED]);
    let mut proofs = Box::new(ArrayStorageProofs::new());
    let _scope = LaneProofScope::enter();
    assert!(heap.prove_array_storage(&mut proofs, 0, array));
    let mut frame = probe(&heap, [array, Value::integer(1), Value::FALSE], Type::ANY);
    frame.span = Some(write_span(&proofs, array));
    assert!(frame.chain.is_none());
    assert_eq!(run(&mut frame, WRITE), Some(Value::FALSE));
    assert_eq!(concrete_record_element(&heap, array, 1), Some(Value::FALSE));
}

fn counted_frame(heap: &Heap, array: Value) -> Probe {
    use crate::staged::counted_loop::MODE_REM;
    let mut frame = probe(heap, [array, Value::integer(1), Value::TRUE], Type::ANY);
    frame.chain = Some(0);
    let words = [1, 8, 1, 7, MODE_REM as i32].map(|n| Value::integer(n).to_bits());
    frame.registers.extend(words);
    frame
}

#[test]
fn a_repeated_store_spends_only_the_taken_edges_it_commits() {
    for fuel in [0, 1, 4, 7, u32::MAX] {
        assert_repeated_store_spends(fuel);
    }
}

/// Runs the repeated store of a counted loop's body with `fuel` and checks it against the scalar
/// steps of the same latch: the taken edges spent, the registers, and the written prefix.
fn assert_repeated_store_spends(fuel: u32) {
    use crate::bytecode::LoopWindow;
    use crate::staged::counted_loop::{CountedLoop, LoopPhase};
    let [base, key, value, window] = [0, 1, 2, 3].map(Register::from_raw);
    let latch = Operation::CountedLoop(CountedLoop {
        phase: LoopPhase::Step { register: key },
        window: LoopWindow::new(window).unwrap(),
        target: 0,
    });
    let body = [
        Operation::LoadConst { destination: value, constant: Constant::untyped(Value::TRUE) },
        Operation::ElementWrite { value, base, key, strict: false },
    ];
    let mut heap = Heap::new();
    let array = array_of(&mut heap, &[Value::integer(0); 10]);
    let mut batch = counted_frame(&heap, array);
    let mut scalar = counted_frame(&heap, array);
    let mut stage = batch.stage;
    let spent = latch.repeat_store(&mut stage, &mut batch, body, fuel).unwrap_or(0);
    assert_eq!(spent, fuel.min(7));
    for _ in 0..spent {
        assert!(matches!(step(&mut stage, &mut scalar, latch), Step::Control(Edge::Target)));
    }
    assert_eq!(batch.registers, scalar.registers);
    assert_written_prefix(&heap, array, spent);
}

fn assert_written_prefix(heap: &Heap, array: Value, spent: u32) {
    let elements = heap.array(array).unwrap().elements(&heap.extras_arena);
    for index in 0..10 {
        let set = (1..=spent as usize).contains(&index);
        let expected = if set { Value::TRUE } else { Value::integer(0) };
        assert_eq!(elements.get(&heap.element_arena, index), Some(expected));
    }
}

mod affine;
