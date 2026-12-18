//! A row run on the abstract stage over its operands' slots tells whether the slots decide every
//! guard it runs (`Abstract::missed`), and what it defines: the kind a closed-world tier reads off
//! the row instead of restating it.

use quench_runtime::bytecode::{Operand, Register};
use quench_runtime::staged::abstract_frame::{AbstractFrame, Slot};
use quench_runtime::staged::abstract_stage::Abstract;
use quench_runtime::staged::numeric::{BitwiseOperation, Domain, UnaryOperation};
use quench_runtime::staged::{NumberOperation, Operation, step};
use quench_runtime::typed_ir::IntRange;
use quench_runtime::vm::operations::{NumberBitwise, NumberUnary};

const LEFT: Register = Register::from_raw(0);
const RIGHT: Register = Register::from_raw(1);
const RESULT: Register = Register::from_raw(2);
const REGISTERS: usize = 3;

/// `operation` run over `slots` (left, right): whether it may miss, and the slot it defines.
fn run(operation: NumberOperation, slots: [Slot; 2]) -> (bool, Slot) {
    let mut frame = AbstractFrame::new(REGISTERS, Slot::ANY);
    frame.slots[LEFT.index()] = slots[0];
    frame.slots[RIGHT.index()] = slots[1];
    let mut stage = Abstract::default();
    step(&mut stage, &mut frame, Operation::Number(operation));
    (stage.missed(), frame.slots[RESULT.index()])
}

fn negate(domain: Domain) -> NumberOperation {
    NumberOperation::Unary(UnaryOperation {
        destination: RESULT,
        source: Operand::register(LEFT),
        operation: NumberUnary::Negate,
        domain,
        mode: quench_runtime::staged::numeric::ArithmeticMode::Canonical,
    })
}

fn bitwise(operation: NumberBitwise) -> NumberOperation {
    NumberOperation::Bitwise(BitwiseOperation {
        destination: RESULT,
        left: Operand::register(LEFT),
        right: Operand::register(RIGHT),
        operation,
        mode: quench_runtime::staged::numeric::ArithmeticMode::Canonical,
    })
}

fn ints(min: i64, max: i64) -> Slot {
    Slot::of_ints(IntRange { min, max })
}

#[test]
fn a_negation_of_positive_int32s_never_misses() {
    let (missed, slot) = run(negate(Domain::Int32), [ints(1, 64), Slot::ANY]);
    assert!(!missed);
    assert_eq!(slot.ty.int_range(), Some(IntRange { min: -64, max: -1 }));
}

#[test]
fn a_negation_that_may_meet_zero_may_miss() {
    let (missed, _) = run(negate(Domain::Int32), [ints(0, 64), Slot::ANY]);
    assert!(missed);
}

#[test]
fn a_mask_bounds_its_result() {
    let (missed, slot) = run(
        bitwise(NumberBitwise::And),
        [Slot::of_ints(IntRange::FULL), ints(255, 255)],
    );
    assert!(!missed);
    assert_eq!(slot.ty.int_range(), Some(IntRange { min: 0, max: 255 }));
}

#[test]
fn a_shift_by_a_constant_keeps_an_int32() {
    let (missed, slot) = run(
        bitwise(NumberBitwise::ShiftRight),
        [ints(0, 1 << 20), ints(4, 4)],
    );
    assert!(!missed);
    assert_eq!(
        slot.ty.int_range(),
        Some(IntRange {
            min: 0,
            max: 1 << 16
        })
    );
}

#[test]
fn a_negation_of_a_range_across_zero_keeps_it_signed() {
    let (missed, slot) = run(negate(Domain::Float64), [ints(-5, 5), Slot::ANY]);
    assert!(!missed);
    assert_eq!(slot.ty, quench_runtime::typed_ir::Type::NUMBER);
}

#[test]
fn a_sum_across_zero_never_overflows() {
    use quench_runtime::staged::numeric::{
        ArithmeticMode, ArithmeticOperation, NegativeZero, Overflow,
    };
    use quench_runtime::vm::operations::NumberArithmetic;
    let add = NumberOperation::Arithmetic(ArithmeticOperation {
        destination: RESULT,
        left: Operand::register(LEFT),
        right: Operand::register(RIGHT),
        operation: NumberArithmetic::Add,
        domain: Domain::Int32,
        overflow: Overflow::Exit,
        zero: NegativeZero::Ignore,
        mode: ArithmeticMode::Canonical,
    });
    let (missed, slot) = run(add, [ints(-5, 5), ints(-3, 7)]);
    assert!(!missed);
    assert_eq!(slot.ty.int_range(), Some(IntRange { min: -8, max: 12 }));
}

#[test]
fn a_remainder_by_a_positive_divisor_stays_below_it() {
    use quench_runtime::staged::numeric::{ArithmeticMode, NegativeZero, RemainderOperation};
    let remainder = NumberOperation::Remainder(RemainderOperation {
        destination: RESULT,
        left: Operand::register(LEFT),
        right: Operand::register(RIGHT),
        domain: Domain::Int32,
        zero: NegativeZero::Ignore,
        divisor_nonzero: true,
        mode: ArithmeticMode::Canonical,
    });
    let (missed, slot) = run(remainder, [ints(0, 1000), ints(1, 16)]);
    assert!(!missed);
    assert_eq!(slot.ty.int_range(), Some(IntRange { min: 0, max: 15 }));
}

#[test]
fn value_equality_only_exposes_two_possible_objects_to_a_hook() {
    use quench_runtime::ValueType;
    use quench_runtime::staged::{Allocation, ArithFrame, Comparison, GeneralBinary};
    use quench_runtime::typed_ir::Type;
    for negated in [false, true] {
        let operator = Comparison::ValueEquality { negated }.operator().unwrap();
        for right in [ValueType::Undefined, ValueType::Object] {
            let mut stage = Abstract::default();
            let mut frame = AbstractFrame::new(REGISTERS, Slot::ANY);
            frame.slots[0] = Slot {
                value: stage.allocate((0, 0), Allocation::Closure { function: 7 }),
                ty: Type::language(ValueType::Function),
            };
            frame.slots[1] = Slot::of_type(Type::language(right));
            let binary = GeneralBinary {
                operator,
                left: Operand::register(LEFT),
                right: Operand::register(RIGHT),
            };
            let (_, ty) = frame.general_binary(&mut stage, binary).unwrap();
            assert_eq!(ty, Type::language(ValueType::Boolean));
            assert_eq!(stage.take_released().contains(&7), right == ValueType::Object);
        }
    }
}
