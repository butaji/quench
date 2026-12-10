//! Staged interpreter tests: decoding.

use super::*;

/// The catalog's staged column and `Operation::decode` agree: every opcode that always decodes
/// has a decoder, one decoded by a tier's proof (`Decoder::Proved`) decodes through
/// `decode_load_name`, and no opcode without a decoder decodes at all.
/// The opcodes whose staged decoding is required to yield an operation for any operand shape.
fn always_decoded_ops() -> [crate::bytecode::Op; 28] {
    use crate::bytecode::Op;
    [
        Op::Move,
        Op::LoadConst,
        Op::LoadLocalPlain,
        Op::StoreLocalPlain,
        Op::Jump,
        Op::JumpFalse,
        Op::JumpTrue,
        Op::LoadThis,
        Op::RequireObjectCoercible,
        Op::ToNumeric,
        Op::ToPropertyKey,
        Op::LoadEnvLocal,
        Op::StoreEnvLocal,
        Op::ArgumentsLength,
        Op::LoadNameTypeof,
        Op::StoreName,
        Op::StoreVarBinding,
        Op::LoadGlobalLexical,
        Op::StoreGlobalLexical,
        Op::ForInNext,
        Op::ForInStart,
        Op::GetIterator,
        Op::IteratorClose,
        Op::AppendArray,
        Op::LoadCapture,
        Op::StoreCapture,
        Op::JumpBinaryFalse,
        Op::Return,
    ]
}

#[test]
fn every_staged_opcode_decodes_to_one_operation() {
    use crate::bytecode::{Decoder, Op, WideInstruction};
    let constants = [Constant::untyped(Value::number(1.0))];
    let context = crate::staged::DecodeContext::of_constants(&constants);
    let always = always_decoded_ops();
    for op in always {
        let instruction = WideInstruction::new(op, 1, 1, 1, 0);
        assert!(op.staged().is_some(), "{op:?}");
        assert!(
            Operation::<u64, ()>::decode(instruction, context).is_some(),
            "{op:?} must decode to a staged operation"
        );
    }
    for index in 0..Op::COUNT {
        let op = Op::from_index(index).unwrap();
        let instruction = WideInstruction::new(op, 1, 1, 1, 0);
        let decoded = Operation::<u64, ()>::decode(instruction, context).is_some();
        assert!(
            op.staged().is_some() || !decoded,
            "{op:?} decodes though the catalog names no decoder"
        );
        if op.staged() == Some(Decoder::Proved) {
            assert!(
                !decoded && Operation::<u64, ()>::decode_load_name(instruction, ()).is_some(),
                "{op:?}"
            );
        }
    }
}

/// A window record carries its register count above its slot (`window_base`); every local access
/// decodes the slot below it (`window_slot`). The plain load and store read the whole immediate as
/// the slot, so in a function with a window plan each took the general step.
#[test]
fn a_window_records_local_access_decodes_its_slot() {
    use crate::bytecode::{Op, WideInstruction};
    let imm = 3 | 40 << u16::BITS;
    let slot = |operation| match operation {
        Some(
            Operation::LoadLocalPlain { slot, .. }
            | Operation::StoreLocalPlain { slot, .. }
            | Operation::LoadLocalChecked { slot, .. }
            | Operation::StoreLocalChecked { slot, .. }
            | Operation::InitializeLocal { slot },
        ) => slot,
        _ => panic!("a local access decodes"),
    };
    for op in [
        Op::LoadLocalPlain,
        Op::StoreLocalPlain,
        Op::LoadLocal,
        Op::StoreLocal,
        Op::InitializeTdz,
    ] {
        assert_eq!(
            slot(Operation::<u64, ()>::decode_local(WideInstruction::new(
                op, 1, 0, 0, imm
            ))),
            3,
            "{op:?}"
        );
    }
}

/// `await`, `yield` and `yield*` decode to their suspension rows, with the registers the general
/// step reads (`b` the value, `c` the delegate's iterator, the immediate's pair its state and `next`
/// method) and resumes into (`a`), and a frame that answers none of the call-outs leaves the row to
/// the interpreter.
#[test]
fn suspensions_decode_to_rows_a_plain_frame_leaves_unresolved() {
    use crate::bytecode::{Op, WideInstruction};
    let context = crate::staged::DecodeContext::of_constants(&[]);
    let pair = crate::bytecode::ImmediateLayout::register_pair_immediate(4, 5);
    for (op, expected) in suspension_decode_cases() {
        let imm = if op == Op::YieldStar { pair } else { 0 };
        let row = Operation::<u64, ()>::decode(WideInstruction::new(op, 1, 2, 3, imm), context);
        let Some(Operation::Suspend {
            kind,
            destination: 1,
            value: 2,
        }) = row
        else {
            panic!("{op:?} decodes to a suspension row")
        };
        assert_eq!(kind, expected, "{op:?}");
        if let Suspension::YieldStar {
            iterator,
            state,
            next,
        } = kind
        {
            assert_eq!(
                (iterator, state, next),
                (3, 4, 5),
                "the delegate's iterator is `c`, its state and method the pair"
            );
        }
        assert_suspension_stays_unresolved(op, kind);
    }
}

/// The three suspending opcodes, each paired with the suspension it must decode to.
fn suspension_decode_cases() -> [(crate::bytecode::Op, Suspension); 3] {
    use crate::bytecode::Op;
    let delegation = Suspension::YieldStar {
        iterator: 3,
        state: 4,
        next: 5,
    };
    [
        (Op::Await, Suspension::Await),
        (
            Op::Yield,
            Suspension::Yield {
                conversion: crate::staged::YieldConversion::Resolve,
            },
        ),
        (Op::YieldStar, delegation),
    ]
}

/// A plain frame has no resolver to answer a suspension, so `step` leaves it unresolved.
fn assert_suspension_stays_unresolved(op: crate::bytecode::Op, kind: Suspension) {
    let mut stage = Concrete::new(std::ptr::null());
    let mut frame = ConcreteFrame {
        registers: vec![0; 6],
        heap: None,
    };
    assert!(
        matches!(
            step(
                &mut stage,
                &mut frame,
                Operation::Suspend {
                    kind,
                    destination: 1,
                    value: 2
                }
            ),
            Step::Unresolved
        ),
        "{op:?}"
    );
}

/// The fast arms of `RequireIteratorResult` and `ToPropertyKey` answer from the register's word
/// alone: an object or array record passes, a direct string is its own key, and every other
/// value leaves for the full operation, writing nothing.
#[test]
fn the_key_and_iterator_fast_arms_decide_from_the_word_alone() {
    let mut heap = Heap::new();
    let mut stage = Concrete::new(std::ptr::null());
    let object = heap.alloc_object(Object::new(Value::NULL));
    let string = heap.alloc_string(crate::vm::wtf16::JsString::from_text("key"));
    for (value, passes) in [
        (object, true),
        (string, false),
        (Value::UNDEFINED, false),
        (Value::integer(1), false),
        (Value::number(0.5), false),
    ] {
        let mut frame = ConcreteFrame {
            registers: vec![value.to_bits()],
            heap: None,
        };
        let step = step(
            &mut stage,
            &mut frame,
            Operation::RequireIteratorResult { register: 0 },
        );
        assert_eq!(matches!(step, Step::Value(_)), passes, "{value:?}");
    }
    assert_property_key_fast_arm(&mut stage, object, string);
}

/// The `ToPropertyKey` fast arm copies a direct string into the destination and leaves every
/// other value for the full operation, which writes `null` to the destination instead.
fn assert_property_key_fast_arm(stage: &mut Concrete, object: Value, string: Value) {
    for (value, copies) in [
        (string, true),
        (object, false),
        (Value::integer(7), false),
        (Value::UNDEFINED, false),
    ] {
        let mut frame = ConcreteFrame {
            registers: vec![value.to_bits(), Value::NULL.to_bits()],
            heap: None,
        };
        let step = step(
            stage,
            &mut frame,
            Operation::PropertyKey {
                destination: 1,
                source: 0,
            },
        );
        assert_eq!(matches!(step, Step::Value(_)), copies, "{value:?}");
        let expected = if copies { value } else { Value::NULL };
        assert_eq!(Value::from_bits(frame.registers[1]), expected, "{value:?}");
    }
}
