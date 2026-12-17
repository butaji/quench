//! Staged interpreter tests: steps.

use super::*;
use crate::staged::numeric::{BitwiseNotOperation, ToNumericOperation};

#[test]
fn step_moves_and_defines_constants_on_the_concrete_stage() {
    let mut stage = crate::staged::tests::stage();
    let mut frame = concrete(vec![0; 4], None);
    let moved = Value::number(41.0);
    frame.registers[1] = moved.to_bits();
    let Step::Value(word) = step(
        &mut stage,
        &mut frame,
        Operation::Move {
            destination: 2,
            source: 1,
        },
    ) else {
        panic!("a move produces a value")
    };
    assert_eq!(Value::from_bits(word), moved);
    assert_eq!(Value::from_bits(frame.registers[2]), moved);
    let constant = Value::number(7.0);
    let Step::Value(word) = step(
        &mut stage,
        &mut frame,
        Operation::LoadConst {
            destination: 3,
            constant: Constant::untyped(constant),
        },
    ) else {
        panic!("a constant produces a value")
    };
    assert_eq!(Value::from_bits(word), constant);
    assert_eq!(Value::from_bits(frame.registers[3]), constant);
}

/// Logical negation is ToBoolean then the canonical boolean: one operation for the
/// interpreter and every tier.
fn assert_logical_not(stage: &mut Concrete, truth: crate::staged::TruthRule, value: Value, expected: bool) {
    let mut frame = concrete(vec![value.to_bits(), 0], None);
    let Step::Value(word) = step(
        stage,
        &mut frame,
        Operation::LogicalNot {
            destination: 1,
            source: 0,
            truth,
        },
    ) else {
        panic!("logical not produces a value")
    };
    assert_eq!(Value::from_bits(word), Value::boolean(expected), "{value:?}");
    assert_eq!(
        Value::from_bits(frame.registers[1]),
        Value::boolean(expected)
    );
}

#[test]
fn staged_logical_not_is_the_javascript_truthiness_negation() {
    let mut stage = crate::staged::tests::stage();
    for (value, expected) in [
        (Value::TRUE, false),
        (Value::FALSE, true),
        (Value::number(0.0), true),
        (Value::number(-0.0), true),
        (Value::number(f64::NAN), true),
        (Value::number(3.0), false),
        (Value::NULL, true),
        (Value::UNDEFINED, true),
    ] {
        assert_logical_not(&mut stage, crate::staged::TruthRule::Coercive, value, expected);
    }
}

/// `~x` of an int32 is `-1 - x`: no overflow, every int32 stays an int32.
#[test]
fn staged_bitwise_not_of_an_int32_is_its_complement() {
    let mut stage = crate::staged::tests::stage();
    for value in [0, 1, -1, 7, i32::MAX, i32::MIN] {
        let mut frame = concrete(vec![Value::integer(value).to_bits(), 0], None);
        let operation = Operation::Number(NumberOperation::BitwiseNot(BitwiseNotOperation {
            destination: 1,
            source: Operand::register(0),
        }));
        assert!(matches!(
            step(&mut stage, &mut frame, operation),
            Step::Value(_)
        ));
        assert_eq!(frame.registers[1] as u32 as i32, !value, "~{value}");
    }
}

#[test]
fn step_jumps_on_the_javascript_truthiness_of_every_value_kind() {
    let mut heap = Heap::new();
    let cases = truthiness_cases(&mut heap);
    for (value, truthy_edge) in cases {
        assert_eq!(
            jump_if_edge(value, true, &heap),
            truthy_edge,
            "JumpTrue {value:?}"
        );
        let falsy_edge = match truthy_edge {
            Edge::Target => Edge::Following,
            Edge::Following => Edge::Target,
            Edge::Entry(_) => unreachable!("a conditional jump takes no table entry"),
            Edge::Leave => unreachable!("a conditional jump leaves no run"),
            Edge::Transfer => unreachable!("a conditional jump transfers no control"),
        };
        assert_eq!(
            jump_if_edge(value, false, &heap),
            falsy_edge,
            "JumpFalse {value:?}"
        );
    }
    assert_unconditional_jump_takes_target();
}

#[test]
fn step_nullish_or_false_truthiness_and_logical_not() {
    let mut heap = Heap::new();
    let empty = heap.alloc_string("".into());
    let obj = heap.alloc_object(crate::heap::Object::new(Value::NULL));
    let mut stage = crate::staged::tests::stage();
    for (value, truthy) in [
        (Value::number(0.0), true),
        (Value::number(-0.0), true),
        (Value::number(f64::NAN), true),
        (empty, true),
        (obj, true),
        (Value::TRUE, true),
        (Value::FALSE, false),
        (Value::NULL, false),
        (Value::UNDEFINED, false),
        (Value::DELETED, false),
    ] {
        assert_nullish_or_false_jump_if(&mut stage, value, truthy);
        assert_logical_not(&mut stage, crate::staged::TruthRule::NullishOrFalse, value, !truthy);
    }
}

fn assert_nullish_or_false_jump_if(stage: &mut Concrete, value: Value, truthy: bool) {
    let mut frame = concrete(vec![value.to_bits(), 0], None);
    let Step::Control(edge) = step(
        stage,
        &mut frame,
        Operation::JumpIf {
            register: 0,
            taken: true,
            truth: crate::staged::TruthRule::NullishOrFalse,
        },
    ) else {
        panic!("nullish_or_false JumpIf never leaves undecided")
    };
    assert_eq!(edge == Edge::Target, truthy, "JumpIf {value:?}");
}

/// One value of every kind with the edge its truthiness takes under `JumpTrue`.
fn truthiness_cases(heap: &mut Heap) -> [(Value, Edge); 11] {
    let empty = heap.alloc_string("".into());
    let text = heap.alloc_string("x".into());
    [
        (Value::number(1.0), Edge::Target),
        (Value::number(-3.5), Edge::Target),
        (Value::number(0.0), Edge::Following),
        (Value::number(-0.0), Edge::Following),
        (Value::number(f64::NAN), Edge::Following),
        (Value::TRUE, Edge::Target),
        (Value::FALSE, Edge::Following),
        (Value::NULL, Edge::Following),
        (Value::UNDEFINED, Edge::Following),
        (empty, Edge::Following),
        (text, Edge::Target),
    ]
}

/// `Jump` takes its target whatever the register holds.
fn assert_unconditional_jump_takes_target() {
    let mut stage = crate::staged::tests::stage();
    let mut frame = concrete(vec![0], None);
    assert!(matches!(
        step(&mut stage, &mut frame, Operation::Jump),
        Step::Control(Edge::Target)
    ));
}

/// The staged ToBoolean decides every value the interpreter's `Value::truthiness` decides
/// from its word alone, the same way, and leaves exactly the heap values whose cell decides.
#[test]
fn staged_truthiness_agrees_with_the_interpreter() {
    let mut heap = Heap::new();
    let object = heap.alloc_object(Object::new(Value::NULL));
    let text = heap.alloc(Cell::Error("text".into()));
    let numbers = [0.0, -0.0, 1.0, -2.5, f64::NAN, f64::INFINITY, 1e300].map(Value::number);
    let values = [
        Value::TRUE,
        Value::FALSE,
        Value::NULL,
        Value::UNDEFINED,
        Value::DELETED,
        Value::integer(0),
        Value::integer(7),
        Value::integer(-1),
        object,
        text,
    ];
    for value in numbers.into_iter().chain(values) {
        let (undecided, truthy) =
            super::value::tagged_truthiness(&mut crate::staged::tests::stage(), value.to_bits());
        let interpreter = value.truthiness().filter(|_| {
            value.direct_object_index().is_some()
                || !value.is_heap()
                || value.direct_array_index().is_some()
        });
        assert_eq!((!undecided).then_some(truthy), interpreter, "{value:?}");
    }
}

#[test]
fn staged_require_object_coercible_rejects_only_null_and_undefined() {
    let coercible = |value: Value| {
        let mut stage = crate::staged::tests::stage();
        let mut frame = concrete(vec![value.to_bits()], None);
        match step(
            &mut stage,
            &mut frame,
            Operation::RequireObjectCoercible { register: 0 },
        ) {
            Step::Value(word) => {
                assert_eq!(word, value.to_bits());
                true
            }
            Step::Unresolved => false,
            Step::Control(_) => panic!("a coercibility test transfers no control"),
        }
    };
    assert!(!coercible(Value::NULL));
    assert!(!coercible(Value::UNDEFINED));
    for value in [
        Value::TRUE,
        Value::FALSE,
        Value::number(0.0),
        Value::number(f64::NAN),
        Value::number(-0.0),
    ] {
        assert!(coercible(value), "{value:?}");
    }
}

#[test]
fn staged_to_numeric_copies_numbers_and_leaves_for_the_rest() {
    let convert = |value: Value| {
        let mut stage = crate::staged::tests::stage();
        let mut frame = concrete(vec![value.to_bits(), Value::UNDEFINED.to_bits()], None);
        match step(
            &mut stage,
            &mut frame,
            Operation::Number(NumberOperation::ToNumeric(ToNumericOperation {
                destination: 1,
                source: 0,
            })),
        ) {
            Step::Value(_) => Some(Value::from_bits(frame.registers[1])),
            Step::Unresolved => {
                assert_eq!(frame.registers[1], Value::UNDEFINED.to_bits());
                None
            }
            Step::Control(_) => panic!("a conversion transfers no control"),
        }
    };
    for value in [
        Value::number(1.5),
        Value::number(-0.0),
        Value::number(f64::NAN),
        Value::number(7.0),
    ] {
        assert_eq!(
            convert(value).map(Value::to_bits),
            Some(value.to_bits()),
            "{value:?}"
        );
    }
    for value in [Value::NULL, Value::UNDEFINED, Value::TRUE] {
        assert_eq!(convert(value), None, "{value:?}");
    }
}

#[test]
fn staged_load_this_leaves_where_the_activation_holds_no_this() {
    let mut stage = crate::staged::tests::stage();
    let mut frame = concrete(vec![Value::NULL.to_bits()], None);
    assert!(matches!(
        step(
            &mut stage,
            &mut frame,
            Operation::LoadThis { destination: 0 }
        ),
        Step::Unresolved
    ));
    assert_eq!(
        frame.registers[0],
        Value::NULL.to_bits(),
        "a load that left writes nothing"
    );
}

#[test]
fn nullish_or_false_checks_the_whole_word_when_the_low_word_is_zero() {
    let mut stage = crate::staged::Concrete::new();
    let falsy = [Value::NULL, Value::UNDEFINED, Value::DELETED, Value::FALSE].map(Value::to_bits);
    for upper in 0..=u16::MAX {
        for payload in [0, u64::from(u32::MAX)]
            .into_iter()
            .chain((0..48).map(|bit| 1u64 << bit))
        {
            let bits = (u64::from(upper) << 48) | payload;
            assert_eq!(
                crate::staged::value::nullish_or_false_truthy(&mut stage, bits),
                !falsy.contains(&bits),
                "{bits:#018x}",
            );
        }
    }
}
