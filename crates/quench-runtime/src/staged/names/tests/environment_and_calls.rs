//! Staged name tests: environment and calls.

use super::*;

#[test]
fn an_environment_local_reads_the_dense_slot_and_leaves_at_a_marker_or_without_storage() {
    let slots = EnvironmentSlots::from_values([Value::number(7.0), Value::DELETED].into_iter());
    let mut frame = Probe::new(2);
    frame.storage = Some(&slots as *const EnvironmentSlots as u64);
    assert!(matches!(
        run(
            &mut frame,
            Row::LoadEnvLocal {
                destination: 1,
                slot: 0
            }
        ),
        Step::Value(_)
    ));
    assert_eq!(Value::from_bits(frame.registers[1]), Value::number(7.0));
    assert!(
        matches!(
            run(
                &mut frame,
                Row::LoadEnvLocal {
                    destination: 0,
                    slot: 1
                }
            ),
            Step::Unresolved
        ),
        "a marker leaves"
    );
    assert!(
        matches!(
            run(
                &mut frame,
                Row::LoadEnvLocal {
                    destination: 0,
                    slot: 2
                }
            ),
            Step::Unresolved
        ),
        "past the run leaves"
    );
    frame.storage = None;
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
    assert_eq!(frame.calls, [(CallOut::LoadEnvLocal { slot: 0 }, Some(0))]);
    frame.declines = true;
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
    let mut frame = Probe::new(3);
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
    frame.declines = true;
    frame.registers[2] = 0;
    assert!(matches!(run(&mut frame, stored), Step::Unresolved));
    assert_eq!(frame.registers[2], 0, "a declined store defines nothing");
}

#[test]
fn an_arguments_length_defines_the_count_or_declines() {
    let mut frame = Probe::new(1);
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
    frame.declines = true;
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
    let mut frame = Probe::new(2);
    frame.keys = vec![Value::number(2.0).to_bits(), Value::number(1.0).to_bits()];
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
        Value::DELETED,
        "exhaustion defines the marker"
    );
    frame.declines = true;
    assert!(matches!(run(&mut frame, next), Step::Unresolved));
}

#[test]
fn an_equality_or_key_the_words_do_not_decide_calls_the_vm_and_a_decided_one_does_not() {
    let mut frame = Probe::new(3);
    frame.registers[..2]
        .copy_from_slice(&[Value::number(1.5).to_bits(), Value::number(2.5).to_bits()]);
    let equality = Row::Equality {
        destination: 2,
        left: Operand::register(0),
        right: Operand::register(1),
        strict: true,
        negated: true,
    };
    assert!(matches!(run(&mut frame, equality), Step::Value(_)));
    assert_eq!(
        frame.calls,
        [(
            CallOut::Equality {
                left: Operand::register(0),
                right: Operand::register(1),
                strict: true,
                negated: true
            },
            Some(2)
        )]
    );
    frame.calls.clear();
    frame.registers[1] = frame.registers[0];
    assert!(matches!(run(&mut frame, equality), Step::Value(_)));
    assert!(frame.calls.is_empty(), "the same word decides it");
    assert_eq!(Value::from_bits(frame.registers[2]), Value::FALSE);
    let key = Row::PropertyKey {
        destination: 2,
        source: 0,
    };
    assert!(matches!(run(&mut frame, key), Step::Value(_)));
    assert_eq!(frame.calls, [(CallOut::PropertyKey { source: 0 }, Some(2))]);
    frame.declines = true;
    assert!(matches!(run(&mut frame, key), Step::Unresolved));
    assert!(
        matches!(
            run(
                &mut frame,
                Row::Equality {
                    destination: 2,
                    left: Operand::register(0),
                    right: Operand::register(1),
                    strict: true,
                    negated: false
                }
            ),
            Step::Value(_)
        ),
        "a decided pair needs no host"
    );
    frame.registers[1] = Value::number(2.5).to_bits();
    assert!(matches!(run(&mut frame, equality), Step::Unresolved));
}

#[test]
fn a_spread_call_and_a_super_construction_call_out_with_their_registers_and_define_the_result() {
    use crate::staged::{Arguments, Passing};
    let mut frame = Probe::new(8);
    let one = Arguments::Window { first: 6, count: 1 };
    let spread = Row::SpreadCall {
        destination: 4,
        callee: 1,
        receiver: 2,
        arguments: one,
        passing: Passing::Iterable,
    };
    assert!(matches!(run(&mut frame, spread), Step::Value(_)));
    let window = Arguments::Window { first: 3, count: 2 };
    let construct = Row::SuperCall {
        destination: 5,
        callee: 1,
        arguments: window,
        passing: Passing::Values,
    };
    assert!(matches!(run(&mut frame, construct), Step::Value(_)));
    assert_eq!(
        frame.calls,
        [
            (
                CallOut::Spread {
                    callee: 1,
                    receiver: 2,
                    arguments: one,
                    passing: Passing::Iterable
                },
                Some(4)
            ),
            (
                CallOut::SuperCall {
                    callee: 1,
                    arguments: window,
                    passing: Passing::Values
                },
                Some(5)
            ),
        ]
    );
    assert_eq!(
        (
            Value::from_bits(frame.registers[4]),
            Value::from_bits(frame.registers[5])
        ),
        (Value::number(9.0), Value::number(9.0))
    );
    frame.declines = true;
    assert!(
        matches!(run(&mut frame, spread), Step::Unresolved),
        "a frame with no host leaves the call to the interpreter"
    );
}
