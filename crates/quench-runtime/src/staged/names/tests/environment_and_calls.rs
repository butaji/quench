//! Staged name tests: environment and calls.

use super::*;
use crate::staged::{GatheredCall, LocalStep};

#[test]
fn an_environment_local_reads_the_dense_slot_and_leaves_at_a_marker_or_past_the_run() {
    // An in-place storage: its run header (two slots, dense, no link), then the slots.
    let storage = [2u64, 0, 0, Value::number(7.0).to_bits(), Value::DELETED.to_bits()];
    let mut frame = names_frame(2);
    frame.hooks.storage = Some(storage.as_ptr() as u64);
    let local = |destination, slot| Row::LoadEnvLocal { destination, slot };
    assert!(matches!(run(&mut frame, local(1, 0)), Step::Value(_)));
    assert_eq!(Value::from_bits(frame.registers[1]), Value::number(7.0));
    assert!(
        matches!(run(&mut frame, local(0, 1)), Step::Unresolved),
        "a marker leaves"
    );
    assert!(
        matches!(run(&mut frame, local(0, 2)), Step::Unresolved),
        "past the run leaves"
    );
}

#[test]
fn an_environment_local_without_storage_is_read_by_the_vm_and_declines_with_the_host() {
    let mut frame = names_frame(2);
    assert!(
        matches!(
            run(
                &mut frame,
                Row::LoadEnvLocal {
                    destination: 0,
                    slot: 0
                }
            ),
            Step::Value(_)
        ),
        "the VM reads it"
    );
    assert_eq!(frame.local_steps, [(LocalStep::Load { slot: 0 }, None)]);
    frame.hooks.answers = false;
    assert!(matches!(
        run(
            &mut frame,
            Row::LoadEnvLocal {
                destination: 0,
                slot: 0
            }
        ),
        Step::Unresolved
    ));
}

#[test]
fn an_environment_store_writes_the_slot_and_the_result_or_declines() {
    let mut frame = names_frame(3);
    frame.registers[0] = Value::number(4.0).to_bits();
    let stored = Row::StoreEnvLocal {
        source: 0,
        slot: 5,
        result: Some(2),
        initialize: false,
    };
    assert!(matches!(run(&mut frame, stored), Step::Value(_)));
    assert_eq!(
        frame.environment_writes,
        [(5, Value::number(4.0).to_bits())]
    );
    assert_eq!(frame.registers[2], frame.registers[0]);
    frame.hooks.answers = false;
    frame.registers[2] = 0;
    assert!(matches!(run(&mut frame, stored), Step::Unresolved));
    assert_eq!(frame.registers[2], 0, "a declined store defines nothing");
}

#[test]
fn an_arguments_length_defines_the_count_or_declines() {
    let mut frame = names_frame(1);
    assert!(matches!(
        run(
            &mut frame,
            Row::ArgumentsLength {
                destination: 0,
                slot: 1
            }
        ),
        Step::Value(_)
    ));
    assert_eq!(Value::from_bits(frame.registers[0]).as_int(), Some(3));
    assert!(
        matches!(
            run(
                &mut frame,
                Row::ArgumentsLength {
                    destination: 0,
                    slot: 2
                }
            ),
            Step::Value(_)
        ),
        "the VM counts it"
    );
    frame.hooks.answers = false;
    assert!(matches!(
        run(
            &mut frame,
            Row::ArgumentsLength {
                destination: 0,
                slot: 2
            }
        ),
        Step::Unresolved
    ));
}

#[test]
fn a_for_in_next_defines_the_next_key_then_takes_the_jump_when_none_is_left() {
    let mut frame = names_frame(2);
    frame.hooks.keys = vec![Value::number(2.0).to_bits(), Value::number(1.0).to_bits()];
    let next = Row::ForInNext {
        destination: 0,
        state: 1,
    };
    assert!(matches!(
        run(&mut frame, next),
        Step::Control(Edge::Following)
    ));
    assert_eq!(Value::from_bits(frame.registers[0]), Value::number(1.0));
    assert!(matches!(
        run(&mut frame, next),
        Step::Control(Edge::Following)
    ));
    assert_eq!(Value::from_bits(frame.registers[0]), Value::number(2.0));
    assert!(matches!(run(&mut frame, next), Step::Control(Edge::Target)));
    assert_eq!(
        Value::from_bits(frame.registers[0]),
        Value::number(2.0),
        "exhaustion writes nothing: the destination keeps the last key"
    );
    frame.hooks.answers = false;
    assert!(matches!(run(&mut frame, next), Step::Unresolved));
}

#[test]
fn an_equality_on_undecided_words_calls_the_vm() {
    let mut frame = names_frame(3);
    frame.registers[..2]
        .copy_from_slice(&[Value::number(1.5).to_bits(), Value::TRUE.to_bits()]);
    let equality = Row::Equality {
        destination: 2,
        left: Operand::register(0),
        right: Operand::register(1),
        strict: false,
        negated: true,
    };
    assert!(matches!(run(&mut frame, equality), Step::Value(_)));
    assert_eq!(
        frame.binaries,
        [GeneralBinary {
            operator: crate::vm::operations::equality_binary_operator(false, true),
            left: Operand::register(0),
            right: Operand::register(1),
        }]
    );
}

#[test]
fn a_decided_equality_or_key_does_not_call_the_vm_and_a_declining_host_leaves_the_undecided() {
    let mut frame = names_frame(3);
    frame.registers[0] = Value::number(1.5).to_bits();
    frame.registers[1] = frame.registers[0];
    let equality = |negated| Row::Equality {
        destination: 2,
        left: Operand::register(0),
        right: Operand::register(1),
        strict: true,
        negated,
    };
    assert!(matches!(run(&mut frame, equality(true)), Step::Value(_)));
    assert!(frame.binaries.is_empty(), "the same word decides it");
    assert_eq!(Value::from_bits(frame.registers[2]), Value::FALSE);
    let key = Row::PropertyKey {
        destination: 2,
        source: 0,
    };
    assert!(matches!(run(&mut frame, key), Step::Value(_)));
    assert_eq!(frame.property_keys, [0]);
    frame.hooks.answers = false;
    assert!(matches!(run(&mut frame, key), Step::Unresolved));
    assert!(
        matches!(run(&mut frame, equality(false)), Step::Value(_)),
        "a decided pair needs no host"
    );
    frame.registers[1] = Value::TRUE.to_bits();
    let loose = Row::Equality {
        destination: 2,
        left: Operand::register(0),
        right: Operand::register(1),
        strict: false,
        negated: true,
    };
    assert!(matches!(run(&mut frame, loose), Step::Unresolved));
}

#[test]
fn a_spread_call_outs_with_its_registers_and_defines_the_result_or_declines() {
    use crate::staged::{Arguments, Passing};
    let mut frame = names_frame(8);
    let one = Arguments::Window { first: 6, count: 1 };
    let spread = Row::SpreadCall {
        destination: 4,
        callee: 1,
        receiver: 2,
        arguments: one,
        passing: Passing::Iterable,
    };
    assert!(matches!(run(&mut frame, spread), Step::Value(_)));
    assert_eq!(
        frame.gathered_calls,
        [GatheredCall {
            callee: 1,
            receiver: Some(2),
            arguments: one,
            passing: Passing::Iterable
        }]
    );
    assert_eq!(Value::from_bits(frame.registers[4]), Value::number(9.0));
    frame.hooks.answers = false;
    assert!(
        matches!(run(&mut frame, spread), Step::Unresolved),
        "a frame with no host leaves the call to the interpreter"
    );
}

#[test]
fn a_super_construction_call_outs_with_its_registers_and_defines_the_result() {
    use crate::staged::{Arguments, Passing};
    let mut frame = names_frame(8);
    let window = Arguments::Window { first: 3, count: 2 };
    let construct = Row::SuperCall {
        destination: 5,
        callee: 1,
        arguments: window,
        passing: Passing::Values,
    };
    assert!(matches!(run(&mut frame, construct), Step::Value(_)));
    assert_eq!(
        frame.gathered_calls,
        [GatheredCall {
            callee: 1,
            receiver: None,
            arguments: window,
            passing: Passing::Values
        }]
    );
    assert_eq!(Value::from_bits(frame.registers[5]), Value::number(9.0));
}
