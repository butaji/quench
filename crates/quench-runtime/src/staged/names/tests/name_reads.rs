//! Staged name tests: name reads.

use super::*;

#[test]
fn a_global_store_passes_its_value_to_the_host_and_declines_with_it() {
    let mut frame = Probe::new(2);
    frame.registers[1] = Value::number(2.0).to_bits();
    assert!(matches!(
        run(
            &mut frame,
            Row::GlobalWrite {
                source: 1,
                atom: 8,
                site: 3,
                initialize: true
            }
        ),
        Step::Value(_)
    ));
    assert_eq!(
        frame.global_writes,
        [(8, 3, Value::number(2.0).to_bits(), true)]
    );
    frame.declines = true;
    assert!(matches!(
        run(
            &mut frame,
            Row::GlobalWrite {
                source: 1,
                atom: 8,
                site: 3,
                initialize: false
            }
        ),
        Step::Unresolved
    ));
}

#[test]
fn a_typeof_load_defines_its_value_and_declines_with_the_host() {
    let mut frame = Probe::new(2);
    assert!(matches!(
        run(
            &mut frame,
            Row::GlobalTypeof {
                destination: 0,
                atom: 8,
                site: 3
            }
        ),
        Step::Value(_)
    ));
    assert_eq!(Value::from_bits(frame.registers[0]), Value::number(1.0));
    frame.declines = true;
    assert!(matches!(
        run(
            &mut frame,
            Row::GlobalTypeof {
                destination: 0,
                atom: 8,
                site: 3
            }
        ),
        Step::Unresolved
    ));
}

#[test]
fn a_protocol_step_names_its_operands_defines_its_result_and_declines_with_the_host() {
    let mut frame = Probe::new(3);
    let iterator = Row::Protocol {
        step: Protocol::GetIterator,
        destination: Some(2),
        operands: [None, Some(1)],
    };
    assert!(matches!(run(&mut frame, iterator), Step::Value(_)));
    assert_eq!(
        frame.calls,
        [(
            CallOut::Protocol {
                step: Protocol::GetIterator,
                operands: [None, Some(1)]
            },
            Some(2)
        )]
    );
    assert_eq!(Value::from_bits(frame.registers[2]), Value::number(9.0));
    frame.registers[2] = 0;
    let append = Row::Protocol {
        step: Protocol::AppendArray {
            length: 1,
            spread: true,
        },
        destination: None,
        operands: [Some(1), None],
    };
    assert!(matches!(run(&mut frame, append), Step::Value(_)));
    assert_eq!(frame.registers[2], 0, "an append defines no register");
    frame.declines = true;
    assert!(matches!(run(&mut frame, iterator), Step::Unresolved));
}

#[test]
fn a_row_that_calls_out_names_the_call_its_frame_receives() {
    let mut frame = Probe::new(3);
    let rows = [
        Row::Protocol {
            step: Protocol::IteratorClose,
            destination: Some(2),
            operands: [None, Some(1)],
        },
        Row::ForInNext {
            destination: 2,
            state: 1,
        },
    ];
    for row in rows {
        run(&mut frame, row);
        let (call, result) = row.call_out().expect("a calling row");
        assert_eq!(frame.calls.last(), Some(&(call, result)));
    }
    assert_eq!(
        CallOut::ForInNext { state: 1 }.operands().fixed,
        [None, Some(Operand::register(1))]
    );
    assert!(Row::<u64, ()>::Jump.call_out().is_none());
}

/// The row the catalog decodes for `op` with immediate `imm` and operands 1, 1, 1.
fn decode_catalog(op: Op, imm: u32) -> Option<Row<u64, ()>> {
    Operation::<u64, ()>::decode(
        WideInstruction::new(op, 1, 1, 1, imm),
        crate::staged::DecodeContext::EMPTY,
    )
}

#[test]
fn the_catalog_decodes_each_environment_opcode() {
    assert!(matches!(
        decode_catalog(Op::LoadEnvLocal, 2),
        Some(Row::LoadEnvLocal {
            destination: 1,
            slot: 2
        })
    ));
    assert!(matches!(
        decode_catalog(Op::StoreEnvLocal, 2),
        Some(Row::StoreEnvLocal {
            source: 1,
            slot: 2,
            ..
        })
    ));
    assert!(matches!(
        decode_catalog(Op::ArgumentsLength, 2),
        Some(Row::ArgumentsLength {
            destination: 1,
            slot: 2
        })
    ));
}

#[test]
fn the_catalog_decodes_each_name_opcode() {
    assert!(matches!(
        decode_catalog(Op::LoadNameTypeof, 4),
        Some(Row::GlobalTypeof {
            destination: 1,
            atom: 4,
            site: 1
        })
    ));
    assert!(matches!(
        decode_catalog(Op::StoreName, 4),
        Some(Row::GlobalWrite {
            source: 1,
            atom: 4,
            site: 1,
            initialize: true
        })
    ));
}

#[test]
fn the_catalog_decodes_each_iteration_opcode() {
    assert!(matches!(
        decode_catalog(Op::ForInNext, 0),
        Some(Row::ForInNext {
            destination: 1,
            state: 1
        })
    ));
    assert!(matches!(
        decode_catalog(Op::GetIterator, 0),
        Some(Row::Protocol {
            step: Protocol::GetIterator,
            destination: Some(1),
            operands: [None, Some(1)]
        })
    ));
    assert!(matches!(
        decode_catalog(Op::AppendArray, 2),
        Some(Row::Protocol {
            step: Protocol::AppendArray {
                length: 2,
                spread: true
            },
            destination: None,
            ..
        })
    ));
}

#[test]
fn a_delete_the_frame_does_not_answer_is_the_vms_and_defines_its_result() {
    let mut frame = Probe::new(3);
    let delete = Row::Delete {
        destination: 0,
        base: 1,
        key: 2,
        strict: true,
    };
    assert!(matches!(run(&mut frame, delete), Step::Value(_)));
    assert_eq!(
        frame.calls,
        [(
            CallOut::Delete {
                base: 1,
                key: 2,
                strict: true
            },
            Some(0)
        )]
    );
    assert_eq!(Value::from_bits(frame.registers[0]), Value::number(9.0));
    assert_eq!(
        CallOut::Delete {
            base: 1,
            key: 2,
            strict: true
        }
        .operands()
        .fixed,
        [Some(Operand::register(1)), Some(Operand::register(2))]
    );
    frame.declines = true;
    assert!(matches!(run(&mut frame, delete), Step::Unresolved));
}

#[test]
fn a_name_read_the_frame_does_not_resolve_is_the_vms_and_a_call_receiver_is_the_interpreters() {
    let mut frame = Probe::new(2);
    let read = Row::LoadName {
        destination: 0,
        atom: 8,
        site: 3,
        receiver: None,
        proof: (),
    };
    assert!(matches!(run(&mut frame, read), Step::Value(_)));
    assert_eq!(
        frame.calls,
        [(CallOut::LoadName { atom: 8, site: 3 }, Some(0))]
    );
    let call = Row::LoadName {
        destination: 0,
        atom: 8,
        site: 3,
        receiver: Some(1),
        proof: (),
    };
    assert!(
        matches!(run(&mut frame, call), Step::Unresolved),
        "a `with` object may be the receiver"
    );
    assert_eq!(frame.calls.len(), 1, "no call-out was made for it");
}

#[test]
fn a_resolved_global_defines_the_name_and_a_calls_receiver_as_undefined() {
    let mut frame = Probe::new(2);
    frame.constant = Some(Value::number(5.0));
    frame.registers[1] = Value::number(1.0).to_bits();
    let call = Row::LoadName {
        destination: 0,
        atom: 8,
        site: 3,
        receiver: Some(1),
        proof: (),
    };
    assert!(matches!(run(&mut frame, call), Step::Value(_)));
    assert_eq!(Value::from_bits(frame.registers[0]), Value::number(5.0));
    assert_eq!(Value::from_bits(frame.registers[1]), Value::UNDEFINED);
    assert!(frame.calls.is_empty(), "the frame's fact answered it");
}

#[test]
fn the_name_reads_decode_with_the_tiers_proof() {
    let decode = |op| Row::<u64, u8>::decode_load_name(WideInstruction::new(op, 1, 2, 0, 4), 7);
    assert!(matches!(
        decode(Op::LoadName),
        Some(Row::LoadName {
            destination: 1,
            atom: 4,
            receiver: None,
            proof: 7,
            ..
        })
    ));
    assert!(matches!(
        decode(Op::LoadNameCall),
        Some(Row::LoadName {
            destination: 1,
            receiver: Some(2),
            ..
        })
    ));
    assert!(decode(Op::Move).is_none());
}

/// The frame's own read of a global that is there (an own data field its hint names, an
/// intrinsic native, an intrinsic name) defines the name, and a call's receiver is `undefined`;
/// the VM is not asked.
#[test]
fn a_name_the_frame_reads_defines_the_name_and_a_calls_receiver_without_the_vm() {
    let mut frame = Probe::new(2);
    frame.read = Some(Value::number(6.0));
    frame.registers[1] = Value::number(1.0).to_bits();
    let call = Row::LoadName {
        destination: 0,
        atom: 8,
        site: 3,
        receiver: Some(1),
        proof: (),
    };
    assert!(matches!(run(&mut frame, call), Step::Value(_)));
    assert_eq!(Value::from_bits(frame.registers[0]), Value::number(6.0));
    assert_eq!(Value::from_bits(frame.registers[1]), Value::UNDEFINED);
    let read = Row::LoadName {
        destination: 0,
        atom: 8,
        site: 3,
        receiver: None,
        proof: (),
    };
    frame.read = Some(Value::number(7.0));
    assert!(matches!(run(&mut frame, read), Step::Value(_)));
    assert_eq!(Value::from_bits(frame.registers[0]), Value::number(7.0));
    assert!(frame.calls.is_empty());
}

/// A read the frame does not answer (a hint the global object's shape no longer fits, a global
/// lexical binding, a name the global object lacks, a `with` scope) is the VM's binding rules
/// for a plain read, whose residual refills the site, and the interpreter's for a call.
#[test]
fn a_name_the_frame_cannot_read_leaves_its_refill_to_the_vm_and_a_call_to_the_interpreter() {
    let mut frame = Probe::new(2);
    let read = Row::LoadName {
        destination: 0,
        atom: 8,
        site: 3,
        receiver: None,
        proof: (),
    };
    assert!(matches!(run(&mut frame, read), Step::Value(_)));
    assert_eq!(
        frame.calls,
        [(CallOut::LoadName { atom: 8, site: 3 }, Some(0))]
    );
    frame.declines = true;
    assert!(
        matches!(run(&mut frame, read), Step::Unresolved),
        "the VM raised (a temporal dead zone, an unresolvable name)"
    );
    let call = Row::LoadName {
        destination: 0,
        atom: 8,
        site: 3,
        receiver: Some(1),
        proof: (),
    };
    assert!(matches!(run(&mut frame, call), Step::Unresolved));
}

/// A global a dependency holds (a binding its layout fixed, a value inherited through the
/// prototype chain the dependency covers) is defined from the fact with no read and no call.
#[test]
fn a_global_a_dependency_holds_is_defined_from_the_fact_with_no_read() {
    let mut frame = Probe::new(2);
    frame.held = Some(Value::number(3.0));
    frame.read = Some(Value::number(99.0));
    let call = Row::LoadName {
        destination: 0,
        atom: 8,
        site: 3,
        receiver: Some(1),
        proof: (),
    };
    assert!(matches!(run(&mut frame, call), Step::Value(_)));
    assert_eq!(
        Value::from_bits(frame.registers[0]),
        Value::number(3.0),
        "the held fact, not the read"
    );
    assert_eq!(Value::from_bits(frame.registers[1]), Value::UNDEFINED);
    assert!(frame.calls.is_empty());
}

/// The global `undefined` is a constant: it defines the name and a call's receiver without a
/// read, whatever the frame's own read would answer.
#[test]
fn the_global_undefined_is_a_constant_no_read_or_call_answers() {
    let mut frame = Probe::new(2);
    frame.constant = Some(Value::UNDEFINED);
    frame.read = Some(Value::number(99.0));
    frame.registers[1] = Value::number(1.0).to_bits();
    let call = Row::LoadName {
        destination: 0,
        atom: 8,
        site: 3,
        receiver: Some(1),
        proof: (),
    };
    assert!(matches!(run(&mut frame, call), Step::Value(_)));
    assert_eq!(
        (
            Value::from_bits(frame.registers[0]),
            Value::from_bits(frame.registers[1])
        ),
        (Value::UNDEFINED, Value::UNDEFINED)
    );
    assert!(frame.calls.is_empty());
}
