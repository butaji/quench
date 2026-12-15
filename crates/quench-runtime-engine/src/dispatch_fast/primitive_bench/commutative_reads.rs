//! Canonical Number result laws and register forwarding below lane dispatch.
use super::*;
use crate::engine_prelude::operations::{
    ADDITION, DIVISION, MULTIPLICATION, SUBTRACTION, number_result_is_commutative,
    number_value_operator,
};

fn operator(destination: u16, left: u16, right: u16) -> LaneInstruction {
    let mut record = LaneInstruction::detached(
        std::ptr::null(),
        destination,
        LaneOperand { imm: 0 },
        NO_CALL_LINK,
    );
    record.b = left;
    record.c = right;
    record
}

#[test]
fn canonical_number_commutativity_covers_signed_zero_nan_and_boundaries() {
    const MIN_SUBNORMAL: f64 = f64::MIN_POSITIVE * f64::EPSILON;
    assert!(number_result_is_commutative(ADDITION));
    assert!(number_result_is_commutative(MULTIPLICATION));
    assert!(!number_result_is_commutative(SUBTRACTION));
    assert!(!number_result_is_commutative(DIVISION));
    let values = [
        0.0,
        -0.0,
        1.0,
        -1.0,
        0.25,
        -0.25,
        f64::from(i32::MIN),
        f64::from(i32::MAX),
        f64::from(i32::MAX) + 1.0,
        f64::MIN_POSITIVE,
        MIN_SUBNORMAL,
        f64::MAX,
        -f64::MAX,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NAN,
    ]
    .map(Value::number);
    for left in values {
        for right in values {
            // Value equality checks encoded bits, including the sign of zero and canonical NaN.
            assert_eq!(
                number_value_operator::<ADDITION>(left, right),
                number_value_operator::<ADDITION>(right, left)
            );
            assert_eq!(
                number_value_operator::<MULTIPLICATION>(left, right),
                number_value_operator::<MULTIPLICATION>(right, left)
            );
        }
    }
}

const REGISTERS: u16 = 3;

fn alias_states<const OP: u32>() {
    let initial = [Value::integer(2), Value::number(3.5), Value::UNDEFINED];
    for update in 0..REGISTERS {
        for read in 0..REGISTERS {
            for left in 0..REGISTERS {
                for right in 0..REGISTERS {
                    if left != read && right != read {
                        continue;
                    }
                    for destination in 0..REGISTERS {
                        let op = operator(destination, left, right);
                        for element in [
                            Value::integer(i32::MAX),
                            Value::number(-0.0),
                            Value::number(0.25),
                            Value::number(f64::NAN),
                            Value::UNDEFINED,
                            Value::NULL,
                            Value::boolean(true),
                        ] {
                            check_alias_state::<OP>(&op, initial, update, read, element);
                        }
                    }
                }
            }
        }
    }
}

/// Checks one alias state: `element` is read through register `read` while `update` is written,
/// and `op` forwards its operands to the same result and register state as the baseline.
fn check_alias_state<const OP: u32>(
    op: &LaneInstruction,
    initial: [Value; REGISTERS as usize],
    update: u16,
    read: u16,
    element: Value,
) {
    let other = if op.b == read { op.c } else { op.b };
    let mut expected = initial;
    let mut actual = initial;
    let baseline = Registers(expected.as_mut_ptr());
    let candidate = Registers(actual.as_mut_ptr());
    for registers in [baseline, candidate] {
        registers.set(Register::from_raw(update), Value::integer(1));
        registers.set(Register::from_raw(read), element);
    }
    let operands = read_number_operands::<OP>(candidate, op, other, element);
    let before = number_value_operator::<OP>(baseline.get(Register::from_raw(op.b)), baseline.get(Register::from_raw(op.c)));
    let after = number_value_operator::<OP>(operands.0, operands.1);
    assert_eq!(before, after);
    assert_operand_order::<OP>(op, baseline, operands);
    store_results(op, baseline, candidate, before, after);
    assert_eq!(expected, actual);
}

/// A non-commutative operator reads its operands in the order the instruction names them.
fn assert_operand_order<const OP: u32>(op: &LaneInstruction, baseline: Registers, operands: (Value, Value)) {
    if !number_result_is_commutative(OP) {
        assert_eq!(operands, (baseline.get(Register::from_raw(op.b)), baseline.get(Register::from_raw(op.c))));
    }
}

/// Writes each result of `op` (where it has one) into its destination, in the baseline and the candidate.
fn store_results(
    op: &LaneInstruction,
    baseline: Registers,
    candidate: Registers,
    before: Option<Value>,
    after: Option<Value>,
) {
    if let Some(value) = before {
        baseline.set(Register::from_raw(op.a), value);
    }
    if let Some(value) = after {
        candidate.set(Register::from_raw(op.a), value);
    }
}

#[test]
fn read_number_forwarding_preserves_aliases_ordered_operations_and_rejection_state() {
    alias_states::<ADDITION>();
    alias_states::<MULTIPLICATION>();
    alias_states::<SUBTRACTION>();
    alias_states::<DIVISION>();
}
