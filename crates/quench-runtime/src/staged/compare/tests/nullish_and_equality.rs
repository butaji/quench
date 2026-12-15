//! Staged comparison tests: nullish and equality.

use super::*;

/// Every operator of the equality family over pairs the words decide: the jump takes the edge
/// the language's own equality names, and the VM is never asked.
#[test]
fn an_equality_the_words_decide_jumps_without_the_vm() {
    let values = [
        Value::integer(1),
        Value::integer(2),
        Value::number(f64::NAN),
        Value::NULL,
        Value::UNDEFINED,
        Value::TRUE,
    ];
    for (strict, negated) in [(false, false), (false, true), (true, false), (true, true)] {
        for (left, right) in values
            .iter()
            .flat_map(|left| values.iter().map(move |right| (*left, *right)))
        {
            let mut frame = compare_frame(&[left, right]);
            let Some(equal) = equality_the_words_decide(left, right, strict) else {
                continue;
            };
            let step = run(&mut frame, Comparison::Equality { strict, negated }, true);
            let holds = equal != negated;
            assert!(
                matches!(step, Step::Control(edge) if edge == if holds { Edge::Following } else { Edge::Target }),
                "{strict} {negated} {left:?} {right:?}"
            );
            assert!(
                frame.binaries.is_empty(),
                "{left:?} {right:?} is decided by its words"
            );
        }
    }
}

/// A pair the words do not decide is the VM's decision, by the comparison's own operator, and a
/// frame with no VM leaves the row to the interpreter.
#[test]
fn an_equality_the_words_leave_is_the_vms_decision() {
    let pair = [Value::number(1.5), Value::TRUE];
    let comparison = Comparison::Equality {
        strict: false,
        negated: true,
    };
    for answer in [true, false] {
        let mut frame = compare_frame(&pair);
        frame.hooks.answer = Some(answer);
        let step = run(&mut frame, comparison, false);
        assert!(
            matches!(step, Step::Control(edge) if edge == if answer { Edge::Target } else { Edge::Following })
        );
        assert_eq!(
            frame.binaries,
            [registers_decision(BinaryOperator::Inequality as u32)]
        );
    }
    let mut frame = compare_frame(&pair);
    assert!(
        matches!(run(&mut frame, comparison, false), Step::Unresolved),
        "no VM decision leaves the row"
    );
}

/// A constant the frame holds no word for leaves the row to the interpreter.
#[test]
fn an_equality_of_a_constant_the_frame_has_no_word_for_is_unresolved() {
    let mut stage = Concrete::new(std::ptr::null());
    let mut frame = concrete(vec![Value::number(1.5).to_bits()], None);
    let operation = Operation::CompareJump {
        comparison: Comparison::Equality {
            strict: true,
            negated: false,
        },
        left: Operand::register(0),
        right: Operand::constant(0).expect("a constant operand"),
        negate: true,
    };
    assert!(matches!(
        crate::staged::step(&mut stage, &mut frame, operation),
        Step::Unresolved
    ));
}

fn nullish_values() -> [Value; 5] {
    [
        Value::NULL,
        Value::UNDEFINED,
        Value::integer(0),
        Value::TRUE,
        Value::number(0.5),
    ]
}

/// A strict test is identity with its constant, whichever nullish value it names; the edge where
/// the register equals it carries the register's exact type, and a jump that `negate`s the test
/// takes the other edge.
#[test]
fn a_strict_nullish_test_is_identity_and_refines_the_edge_where_it_holds() {
    for (expected, constant) in [
        (ValueType::Null, Value::NULL),
        (ValueType::Undefined, Value::UNDEFINED),
    ] {
        assert_strict_nullish_edges(expected, constant);
    }
}

/// A loose test holds for `null` and `undefined` alike and for nothing else, and where an IsHTMLDDA
/// object can exist a heap cell outside the records leaves the row to the interpreter.
#[test]
fn a_loose_nullish_test_holds_for_both_nullish_values_and_leaves_a_cell_that_may_be_htmldda() {
    let cell = Value::from_bits(crate::value::ValueLayout::HEAP_TAG | 1);
    for expected in [ValueType::Null, ValueType::Undefined] {
        for value in [
            Value::NULL,
            Value::UNDEFINED,
            Value::integer(0),
            Value::FALSE,
            Value::number(0.5),
            Value::NAN,
        ] {
            let mut frame = compare_frame(&[value, Value::NULL]);
            let step = run(&mut frame, nullish_test(expected, false, false), true);
            let equal = value.is_null() || value.is_undefined();
            assert!(
                matches!(step, Step::Control(edge) if edge == if equal { Edge::Following } else { Edge::Target }),
                "{value:?}"
            );
            assert_refined_edges(&frame, Type::NULLISH, Edge::Following);
        }
        let mut frame = compare_frame(&[cell, Value::NULL]);
        assert!(matches!(
            run(&mut frame, nullish_test(expected, false, false), true),
            Step::Unresolved
        ));
        assert!(frame.refined.is_empty(), "a left test proves nothing");
        frame.hooks.no_html_dda = true;
        let step = run(&mut frame, nullish_test(expected, false, false), true);
        assert!(
            matches!(step, Step::Control(Edge::Target)),
            "with no IsHTMLDDA object a cell is no nullish value"
        );
    }
}

/// A register type that decides the test folds it: no word is read, and no fact is offered.
#[test]
fn a_type_that_decides_a_nullish_test_folds_it() {
    let undefined = Type::language(ValueType::Undefined);
    for (ty, strict, expected, equal) in [
        (undefined, true, ValueType::Undefined, true),
        (undefined, true, ValueType::Null, false),
        (undefined, false, ValueType::Null, true),
        (Type::INT32, true, ValueType::Null, false),
        (Type::NUMBER, false, ValueType::Undefined, false),
        (Type::DIRECT_OBJECT_FAMILY, false, ValueType::Null, false),
    ] {
        let mut frame = compare_frame(&[Value::NULL, Value::NULL]);
        frame.hooks.types = vec![Some(ty)];
        let step = run(&mut frame, nullish_test(expected, strict, false), false);
        assert!(
            matches!(step, Step::Control(edge) if edge == if equal { Edge::Target } else { Edge::Following }),
            "{ty:?} {strict}"
        );
        assert!(frame.refined.is_empty());
    }
    let mut frame = compare_frame(&[Value::NULL, Value::NULL]);
    frame.hooks.types = vec![Some(Type::ANY)];
    run(
        &mut frame,
        nullish_test(ValueType::Null, true, false),
        false,
    );
    assert_refined_edges(&frame, Type::language(ValueType::Null), Edge::Target);
}

fn assert_refined_edges(frame: &TestFrame<'_>, matched: Type, equal: Edge) {
    let other = if equal == Edge::Target { Edge::Following } else { Edge::Target };
    assert_eq!(
        frame.refined,
        [(0, matched, equal), (0, matched.complement_languages(), other)]
    );
}

/// The constants a nullish test names are exactly `null` and `undefined`.
#[test]
fn only_null_and_undefined_are_nullish_constants() {
    assert_eq!(nullish_of(Value::NULL), Some(ValueType::Null));
    assert_eq!(nullish_of(Value::UNDEFINED), Some(ValueType::Undefined));
    assert_eq!(nullish_of(Value::FALSE), None);
}

/// A bitwise test jumps where the operator's bits are zero, whether its operands are int32s or
/// Numbers truncated modulo 2^32; an operand that is no Number leaves the row, and the Number the
/// operator would make is never made (no VM decision either).
#[test]
fn a_bitwise_jump_tests_the_bits_the_operator_makes_of_the_truncated_operands() {
    let operations = [
        NumberBitwise::And,
        NumberBitwise::Or,
        NumberBitwise::Xor,
        NumberBitwise::ShiftLeft,
        NumberBitwise::ShiftRight,
        NumberBitwise::ShiftRightUnsigned,
    ];
    let operands = bitwise_operands();
    for operation in operations {
        for (left, left_bits) in operands {
            for (right, right_bits) in operands {
                let mut frame = compare_frame(&[left, right]);
                let nonzero = bits(operation, left_bits, right_bits) != 0;
                let step = run(&mut frame, Comparison::Bitwise(operation), true);
                assert!(
                    matches!(step, Step::Control(edge) if edge == if nonzero { Edge::Following } else { Edge::Target }),
                    "{operation:?} {left:?} {right:?}"
                );
                assert!(frame.binaries.is_empty());
            }
        }
        let mut frame = compare_frame(&[Value::TRUE, Value::integer(1)]);
        assert!(
            matches!(
                run(&mut frame, Comparison::Bitwise(operation), true),
                Step::Unresolved
            ),
            "a Boolean is no Number"
        );
    }
}

/// A Boolean test is identity with its constant, whichever side the jump negates, and asks the VM
/// nothing.
#[test]
fn a_boolean_test_is_identity_with_its_constant() {
    let values = [
        Value::TRUE,
        Value::FALSE,
        Value::UNDEFINED,
        Value::integer(1),
        Value::number(0.5),
    ];
    for expected in [true, false] {
        for (negated, negate) in [(false, false), (false, true), (true, false), (true, true)] {
            for value in values {
                let mut frame = compare_frame(&[value, Value::boolean(expected)]);
                let step = run(
                    &mut frame,
                    Comparison::Boolean { expected, negated },
                    negate,
                );
                let holds = (value == Value::boolean(expected)) != negated;
                assert!(
                    matches!(step, Step::Control(edge) if edge == if holds != negate { Edge::Target } else { Edge::Following }),
                    "{expected} {negated} {negate} {value:?}"
                );
                assert!(frame.binaries.is_empty());
            }
        }
    }
}

/// A strict nullish test against `constant` is identity, and refines its equal edge with the exact type.
fn assert_strict_nullish_edges(expected: ValueType, constant: Value) {
    let values = nullish_values();
    for (negated, negate) in [(false, false), (false, true), (true, false), (true, true)] {
        for value in values {
            let mut frame = compare_frame(&[value, constant]);
            let step = run(&mut frame, nullish_test(expected, true, negated), negate);
            let equal = value == constant;
            let taken = equal ^ negated ^ negate;
            assert!(
                matches!(step, Step::Control(edge) if edge == if taken { Edge::Target } else { Edge::Following }),
                "{expected:?} {negated} {negate} {value:?}"
            );
            let equal_edge = if negated == negate {
                Edge::Target
            } else {
                Edge::Following
            };
            assert_refined_edges(&frame, Type::language(expected), equal_edge);
            assert!(frame.binaries.is_empty());
        }
    }
}

/// Operands of each bitwise test, with the number each truncates to.
fn bitwise_operands() -> [(Value, i32); 10] {
    [
        (Value::integer(0), 0),
        (Value::integer(1), 1),
        (Value::integer(-1), -1),
        (Value::integer(5), 5),
        (Value::integer(i32::MIN), i32::MIN),
        (Value::integer(32), 32),
        (Value::integer(33), 33),
        (Value::number(4294967297.0), 1),
        (Value::number(-4294967296.0), 0),
        (Value::number(2.5), 2),
    ]
}
