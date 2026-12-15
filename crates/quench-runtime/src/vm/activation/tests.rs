use super::*;

#[test]
fn call_completion_preserves_other_modes_and_consumes_promise_lease_once() {
    let old_fields = std::mem::size_of::<Option<Value>>()
        + std::mem::size_of::<Option<crate::heap::RootId>>()
        + std::mem::size_of::<Option<super::super::generator::GeneratorResume>>();
    assert!(std::mem::size_of::<CallCompletion>() < old_fields);
    eprintln!(
        "call completion: {} bytes; previous independent fields: {old_fields}; step: {}; pending: {}",
        std::mem::size_of::<CallCompletion>(),
        std::mem::size_of::<super::super::StepResult>(),
        std::mem::size_of::<super::super::dispatch_frame::PendingGeneralCall>()
    );
    let this = Value::number(17.0);
    let mut constructor = CallCompletion::Constructor(this);
    assert!(constructor.take_generator().is_none());
    assert!(constructor.take_promise().is_none());
    assert!(matches!(constructor, CallCompletion::Constructor(receiver) if receiver == this));
    let mut vm = super::super::Vm::new(crate::test_host::TestHost::default());
    let root = vm.heap.root(Value::number(42.0));
    let mut promise = CallCompletion::Promise(root);
    assert!(promise.take_generator().is_none());
    assert!(promise.is_settling());
    assert_eq!(promise.take_promise(), Some(root));
    assert!(matches!(promise, CallCompletion::Value));
    assert!(promise.take_promise().is_none());
    assert_eq!(vm.heap.root_value(root), Some(Value::number(42.0)));
    assert!(vm.heap.release_root(root));
    assert!(vm.heap.root_value(root).is_none());
}

#[test]
fn continuation_roots_include_frame_and_completion_values() {
    let frame = suspended_frame_fixture();
    let continuation = Continuation::suspend(
        frame,
        Resumption::Await(Value::heap(6)),
        Some(crate::bytecode::Register::from_raw(1)),
        Value::heap(7),
    );
    let mut roots = Vec::new();
    continuation.extend_roots(&mut roots);
    assert_eq!(
        roots,
        [
            Value::heap(9),
            Value::heap(10),
            Value::heap(11),
            Value::heap(1),
            Value::heap(2),
            Value::heap(4),
            Value::heap(8),
            Value::heap(5),
            Value::heap(6),
            Value::heap(7)
        ]
    );
    // The resumed frame keeps the suspended state, its call's `this` decision included, and starts
    // its own run anew.
    let frame = continuation.frame.into_frame(0, Default::default());
    assert_eq!(frame.original_arguments, [Value::heap(10)]);
    assert_eq!(frame.with_objects, [Value::heap(11)]);
    assert_eq!((frame.function, frame.pc, frame.with_base), (3, 7, 0));
    assert_eq!(frame.initialized_registers, frame.registers.len());
    assert!(frame.pc_is_resume && frame.fixed_this);
}

fn assert_collection_clears_dead(mut collected: Continuation) {
    collected.frame.settle_registers(5);
    assert_eq!(
        &collected.frame.registers[..],
        [Value::heap(1), Value::UNDEFINED, Value::heap(3)]
    );
}

fn suspended_registers(epoch: u64) -> Continuation {
    use crate::compile::liveness::RegisterSet;
    let mut frame = Box::new(super::super::Frame::empty(ProgramId::MAIN, 0, Default::default()));
    frame.registers = crate::vm::register_file::RegisterFile::from_registers(&[
        Value::heap(1),
        Value::heap(2),
        Value::heap(3),
    ]);
    let mut continuation = Continuation::suspend(
        frame,
        Resumption::Await(Value::UNDEFINED),
        None,
        Value::UNDEFINED,
    );
    continuation
        .frame
        .suspend_registers((Some(RegisterSet::from(0b101u64)), epoch));
    continuation
}

/// A suspension keeps its dead registers' values, untraced, and clears them on resume
/// only when a collection ran since it suspended.
#[test]
fn dead_registers_clear_on_resume_only_after_a_collection() {
    let mut quiet = suspended_registers(4);
    let mut roots = Vec::new();
    quiet.extend_roots(&mut roots);
    assert!(
        roots.contains(&Value::heap(1))
            && roots.contains(&Value::heap(3))
            && !roots.contains(&Value::heap(2))
    );
    quiet.frame.settle_registers(4);
    assert_eq!(
        &quiet.frame.registers[..],
        [Value::heap(1), Value::heap(2), Value::heap(3)]
    );
    assert!(quiet.frame.live_registers().is_none());
    assert_collection_clears_dead(suspended_registers(4));
}

/// A frame of function 3 at pc 7 with a heap value in every root position.
fn suspended_frame_fixture() -> Box<super::super::Frame> {
    let mut frame = Box::new(super::super::Frame::empty(ProgramId::MAIN, 0, Default::default()));
    frame.context = CallOrigin::Function(Value::heap(9));
    frame.original_arguments = vec![Value::heap(10)];
    frame.function = 3;
    frame.pc = 7;
    frame.env = Value::heap(1);
    frame.this = Value::heap(2);
    frame.locals = vec![Value::heap(4)];
    frame.dynamic_bindings = vec![(0, Value::heap(8))];
    frame.registers = crate::vm::register_file::RegisterFile::from_registers(&[Value::heap(5)]);
    frame.with_objects = vec![Value::heap(11)];
    frame.with_base = 3;
    frame.fixed_this = true;
    frame
}
