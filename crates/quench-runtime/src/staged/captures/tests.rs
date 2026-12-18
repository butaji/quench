use super::*;
use crate::Value;
use crate::staged::test_frame::{Hooks, TestFrame};
use crate::bytecode::{Op, Register, WideInstruction};
use crate::staged::tests::run_step as run;

/// A frame of three registers over a function's capture slots, as the interpreter's access sees
/// them: an uninitialized slot (`Value::DELETED`, a marker) takes neither a read nor a store.
fn frame(slots: &[Value]) -> TestFrame<'static> {
    TestFrame::with(
        vec![0; 3],
        Hooks {
            slots: slots.iter().map(|value| value.to_bits()).collect(),
            ..Default::default()
        },
    )
}

/// The row reads what the slots hold, through the frame's access, and a slot the access
/// declines (a marker, past the run, a deeper scope) defines nothing.
#[test]
fn a_capture_read_defines_its_register_from_the_slot_or_declines() {
    let slots = [Value::number(2.5), Value::DELETED, Value::UNDEFINED];
    for (depth, slot) in [(0, 0), (0, 1), (0, 2), (0, 3), (1, 0)] {
        let mut capture = frame(&slots);
        let probe = (depth == 0)
            .then(|| slots.get(usize::from(slot)).copied())
            .flatten()
            .filter(|value| !value.is_internal_marker());
        let step = run(
            &mut capture,
            Operation::LoadCapture {
                destination: Register::from_raw(1),
                depth,
                slot,
                root: false,
            },
        );
        match (step, probe) {
            (Step::Value(word), Some(expected)) => {
                assert_eq!(word, expected.to_bits(), "slot {slot} depth {depth}");
                assert_eq!(capture.registers[1], word);
            }
            (Step::Unresolved, None) => {
                assert_eq!(capture.registers[1], 0, "a declined read defines nothing")
            }
            _ => panic!("slot {slot} depth {depth} disagrees with the probe"),
        }
    }
}

/// A root read is the frame's to answer: a frame with no projected binding declines it, and
/// the same slot read as a function's own capture defines its register.
#[test]
fn a_root_capture_read_asks_the_frame_for_the_root_binding() {
    let mut capture = frame(&[Value::number(2.5)]);
    let read = |root| Operation::LoadCapture {
        destination: Register::from_raw(1),
        depth: 0,
        slot: 0,
        root,
    };
    assert!(matches!(run(&mut capture, read(true)), Step::Unresolved));
    assert_eq!(
        capture.registers[1], 0,
        "a declined root read defines nothing"
    );
    assert!(
        matches!(run(&mut capture, read(false)), Step::Value(word) if word == Value::number(2.5).to_bits())
    );
}

#[test]
fn a_capture_store_writes_the_source_once_or_declines() {
    let mut capture = frame(&[Value::UNDEFINED, Value::DELETED]);
    capture.registers[0] = Value::number(7.0).to_bits();
    assert!(
        matches!(run(&mut capture, Operation::StoreCapture { source: Register::from_raw(0), depth: 0, slot: 0 }),
        Step::Value(word) if word == Value::number(7.0).to_bits())
    );
    assert_eq!(capture.hooks.slots[0], Value::number(7.0).to_bits());
    assert!(matches!(
        run(
            &mut capture,
            Operation::StoreCapture {
                source: Register::from_raw(0),
                depth: 0,
                slot: 1
            }
        ),
        Step::Unresolved
    ));
    assert_eq!(
        capture.hooks.slots[1],
        Value::DELETED.to_bits(),
        "an uninitialized binding keeps its marker"
    );
}

/// `LoadCapture` and `StoreCapture` decode to the rows, a returning read to none.
#[test]
fn the_capture_opcodes_decode_to_their_rows() {
    let imm = crate::bytecode::ImmediateLayout::capture_immediate(1, 4);
    let load = Operation::<u64, ()>::decode(
        WideInstruction::new(Op::LoadCapture, 2, 0, 0, imm),
        crate::staged::DecodeContext::EMPTY,
    );
    assert!(load.and_then(Operation::as_load_capture).is_some_and(|l| {
        l.destination == Register::from_raw(2) && l.depth == 1 && l.slot == 4 && !l.root
    }));
    let store = Operation::<u64, ()>::decode(
        WideInstruction::new(Op::StoreCapture, 3, 0, 0, imm),
        crate::staged::DecodeContext::EMPTY,
    );
    assert!(store.and_then(Operation::as_store_capture).is_some_and(|s| {
        s.source == Register::from_raw(3) && s.depth == 1 && s.slot == 4
    }));
    let returning = WideInstruction::new(
        Op::LoadCapture,
        2 | crate::bytecode::RETURN_REGISTER,
        0,
        0,
        imm,
    );
    assert!(
        Operation::<u64, ()>::decode(returning, crate::staged::DecodeContext::EMPTY).is_none()
    );
}
