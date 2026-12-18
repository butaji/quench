//! The numeric instructions' rows: a Number operation or a numeric jump decoded over the frame's Number registers,
//! and the staged operators the decode of a numeric instruction names.

use super::*;
use quench_runtime::staged::TruthRule;

/// The row of a numeric instruction: `None` when the instruction is not one, `Some(None)` when it
/// is one a row cannot take.
pub fn numeric_row(
    numbers: Numbers,
    instruction: WideInstruction,
) -> Option<Option<Decoded>> {
    let plain = instruction.result_flags() == 0;
    if let Some(row) = staged_row(numbers, instruction) {
        return Some(row);
    }
    // `-x` and `+x`: the Number unary the interpreter's operations name (`NumberUnary`).
    if let Some((operation, mode)) =
        quench_runtime::staged::numeric::ArithmeticMode::unary_from_js_instruction(
            instruction.op(),
            instruction.imm(),
        )
    {
        return Some(unary_row(instruction, operation, mode).filter(|_| plain));
    }
    if let Some((destination, index)) = Operation::<(), ()>::decode_constant_load(instruction) {
        return Some(
            load_const(numbers, destination, index)
                .ok()
                .filter(|_| plain),
        );
    }
    if let Some(row) = meaning_row(numbers, instruction, plain) {
        return Some(row);
    }
    None
}

fn meaning_row(
    numbers: Numbers,
    instruction: WideInstruction,
    plain: bool,
) -> Option<Option<Decoded>> {
    use quench_runtime::staged::meaning_facts::denotes_numeric_arithmetic;
    if quench_runtime::staged::row_facts::RowFacts::of(instruction).binary_meaning {
        return Some(
            binary(numbers, instruction)
                .ok()
                .map(|row| Decoded {
                    generic: true,
                    ..row
                })
                .filter(|_| plain),
        );
    }
    if denotes_numeric_arithmetic(instruction) {
        return Some(binary(numbers, instruction).ok().filter(|_| plain));
    }
    None
}

/// The row of an instruction the staged operation it denotes names (`decoded`): the moves, jumps and Number
/// operations of the loop's own kinds. `None` where the operation is none of them (the caller goes on).
fn staged_row(numbers: Numbers, instruction: WideInstruction) -> Option<Option<Decoded>> {
    use quench_runtime::staged::meaning_facts::{counted_step_parts, is_move_operation, is_to_numeric_operation};
    let copy = || {
        Decoded::number(
            Kind::Move,
            Some(instruction.result_register()),
            Some(Source::Register(instruction.register_b())),
            None,
            None,
        )
    };
    let plain = instruction.result_flags() == 0;
    // The moves and jumps by the staged operation the instruction denotes (`decoded`).
    let op = crate::compiled::decoded(instruction);
    if is_move_operation(op.as_ref()) {
        Some(plain.then(copy))
    // A Number operand is its own numeric value: the loop's entry guards and its own rows prove
    // it, and a function's row proves it itself (`checked`).
    } else if is_to_numeric_operation(op.as_ref()) {
        Some(plain.then(|| Decoded {
            checked: true,
            ..copy()
        }))
    } else if let Some(window) = quench_runtime::staged::meaning_facts::counted_prep_parts(op.as_ref()) {
        Some(plain.then(|| counted_prep(window, instruction.jump_target())))
    } else if let Some((window, visible)) = counted_step_parts(op.as_ref()) {
        Some(plain.then(|| counted_step(window, visible, instruction.jump_target())))
    } else {
        jump_row(op, instruction, numbers, plain)
    }
}

/// The row of a counted loop's preparation: reads counter (`a`), limit (`b`), and step (`base`), writes
/// remaining count and mode (`also`), and branches to `target` when the loop skips.
fn counted_prep(window: quench_runtime::bytecode::LoopWindow, target: u32) -> Decoded {
    let mut written = [window.remaining(), window.mode()].into_iter();
    Decoded {
        also: std::array::from_fn(|_| written.next()),
        base: Some(window.step()),
        ..Decoded::number(
            Kind::CountedPrep,
            None,
            Some(Source::Register(window.counter())),
            Some(Source::Register(window.limit())),
            Some(target),
        )
    }
}

/// The row of a counted loop's step: the window from its counter's frame slot (`a`), the visible register its
/// destination, back to `target` while the count runs. It writes the window beside its destination (`also`).
fn counted_step(window: quench_runtime::bytecode::LoopWindow, visible: Register, target: u32) -> Decoded {
    let mut written = window.registers().into_iter();
    Decoded {
        also: std::array::from_fn(|_| written.next()),
        ..Decoded::number(Kind::CountedStep, Some(visible), Some(Source::Register(window.counter())), None, Some(target))
    }
}

/// The row of a Number operation over a register that its loop takes: a `!x`, an increment or decrement, or else an
/// int32 case index (`int_case_row`).
fn number_op_row(op: Option<Operation<(), ()>>, plain: bool) -> Option<Option<Decoded>> {
    use quench_runtime::staged::meaning_facts::{inc_dec_parts, logical_not_parts};
    // `!x`: the boolean of its truthiness.
    if let Some((destination, source, truth)) = logical_not_parts(op.as_ref()) {
        return Some(plain.then(|| {
            Decoded::number(
                match truth {
                    TruthRule::Coercive => Kind::Not,
                    TruthRule::NullishOrFalse => Kind::NotNullishOrFalse,
                },
                Some(destination),
                Some(Source::Register(source)),
                None,
                None,
            )
        }));
    }
    // `++`/`--`: the int32 update by one (the row's overflow leaves, as the staged one does).
    if let Some((destination, source, decrement)) = inc_dec_parts(op.as_ref()) {
        return Some(plain.then(|| {
            Decoded::number(
                if decrement { Kind::Sub } else { Kind::Add },
                Some(destination),
                Some(Source::Register(source)),
                Some(Source::Constant(Value::integer(1).to_bits())),
                None,
            )
        }));
    }
    int_case_row(op, plain)
}

/// The row of an int32 case index: its operand's case slot among the labels from `minimum` to `maximum`.
fn int_case_row(op: Option<Operation<(), ()>>, plain: bool) -> Option<Option<Decoded>> {
    // `IntCaseIndex`: the case slot of the operand among the labels from `minimum` (its immediate) to `maximum`, which
    // the row takes as `Decoded::hole` (the stencil's hole 3).
    // A register operand only: the row reads its operand from a frame slot.
    let (destination, source, minimum, maximum) =
        quench_runtime::staged::meaning_facts::int_case_parts(op.as_ref())?;
    Some(
        source
            .register_index()
            .filter(|_| plain)
            .map(|source| Decoded {
                hole: u64::from(maximum as u32),
                ..Decoded::number(
                    Kind::IntCase,
                    Some(destination),
                    Some(Source::Register(source)),
                    Some(Source::Constant(Value::integer(minimum).to_bits())),
                    None,
                )
            }),
    )
}

/// The row of a jump or a comparison jump, or else of the Number operation after them (`number_op_row`).
fn jump_row(
    op: Option<Operation<(), ()>>,
    instruction: WideInstruction,
    numbers: Numbers,
    plain: bool,
) -> Option<Option<Decoded>> {
    use quench_runtime::staged::meaning_facts::{
        is_jump_operation, jump_if_parts, negated_comparison_jump,
    };
    if is_jump_operation(op.as_ref()) {
        return Some(Some(Decoded::number(
            Kind::Jump,
            None,
            None,
            None,
            Some(instruction.jump_target()),
        )));
    }
    if let Some((register, taken, truth)) = jump_if_parts(op.as_ref()) {
        return Some(Some(truthiness_jump(instruction, register, taken, truth)));
    }
    // A comparison jump (`JumpBinaryFalse`): a Number relation, or `==`/`===` (`!=`/`!==`)
    // of Numbers, which the loop's entry guards and its own rows prove its operands are.
    if let Some((comparison, left, right)) = negated_comparison_jump(op.as_ref()) {
        return Some(relation_jump(numbers, instruction, comparison, (left, right)).ok());
    }
    number_op_row(op, plain)
}

/// A jump on `register`'s truthiness: taken where it is truthy (`taken`, `JumpTrue`) or falsy.
fn truthiness_jump(
    instruction: WideInstruction,
    register: quench_runtime::bytecode::Register,
    taken: bool,
    truth: TruthRule,
) -> Decoded {
    let kind = match (truth, taken) {
        (TruthRule::Coercive, true) => Kind::JumpTrue,
        (TruthRule::Coercive, false) => Kind::JumpFalse,
        (TruthRule::NullishOrFalse, true) => Kind::JumpTrueNullishOrFalse,
        (TruthRule::NullishOrFalse, false) => Kind::JumpFalseNullishOrFalse,
    };
    Decoded::number(
        kind,
        None,
        Some(Source::Register(register)),
        None,
        Some(instruction.jump_target()),
    )
}

/// The row of a Number unary over a register: `-` the negation of a Number, `+` a Number as it
/// is (proved, as `ToNumeric` is).
fn unary_row(
    instruction: WideInstruction,
    operation: quench_runtime::vm::operations::NumberUnary,
    mode: quench_runtime::staged::numeric::ArithmeticMode,
) -> Option<Decoded> {
    use quench_runtime::staged::numeric::ArithmeticMode;
    use quench_runtime::vm::operations::NumberUnary;
    let (result, operand) = (
        instruction.result_register(),
        Some(Source::Register(instruction.register_b())),
    );
    let row = |kind| Decoded::number(kind, Some(result), operand, None, None);
    Some(match (operation, mode) {
        (NumberUnary::Negate, ArithmeticMode::Canonical) => row(Kind::Neg),
        (NumberUnary::Negate, ArithmeticMode::Exact) => row(Kind::ExactNeg),
        (NumberUnary::Plus, _) => Decoded {
            checked: true,
            ..row(Kind::Move)
        },
    })
}

/// The staged row (`staged_rows.rs`) of a `Binary` that no numeric row takes: `%`, and a relation or an equality as its
/// value. `kind_of` names none of them for a value form, so they reach the lowering (`steps::fast_arm`).
pub fn staged_binary(operator: u32) -> Option<u8> {
    use numeric::row_names as rows;
    use quench_runtime::vm::operations::{BINARY_OP_VALUE_EQUAL, BINARY_OP_VALUE_NOT_EQUAL};
    [
        (BinaryOperator::Remainder as u32, rows::STAGED_REMAINDER),
        (BinaryOperator::LessThan as u32, rows::STAGED_RELVAL_LT),
        (BinaryOperator::LessEqualThan as u32, rows::STAGED_RELVAL_LE),
        (BinaryOperator::GreaterThan as u32, rows::STAGED_RELVAL_GT),
        (BinaryOperator::GreaterEqualThan as u32, rows::STAGED_RELVAL_GE),
        (BinaryOperator::Equality as u32, rows::STAGED_LOOSE_EQ),
        (BinaryOperator::Inequality as u32, rows::STAGED_LOOSE_NE),
        (BinaryOperator::StrictEquality as u32, rows::STAGED_STRICT_EQ),
        (BinaryOperator::StrictInequality as u32, rows::STAGED_STRICT_NE),
        (BINARY_OP_VALUE_EQUAL, rows::STAGED_VALUE_EQ),
        (BINARY_OP_VALUE_NOT_EQUAL, rows::STAGED_VALUE_NE),
    ]
    .into_iter()
    .find(|(candidate, _)| *candidate == operator)
    .map(|(_, code)| code)
}

/// The staged row of a `Unary` that no unary row takes: `~` (JS and Lua) and `void`.
pub fn staged_unary(operator: u32) -> Option<u8> {
    [
        (
            UnaryOperator::BitwiseNot as u32,
            numeric::row_names::STAGED_BITWISE_NOT,
        ),
        (
            quench_runtime::bytecode::UNARY_OP_INT64_NOT,
            numeric::row_names::STAGED_BITWISE_NOT,
        ),
        (UnaryOperator::Void as u32, numeric::row_names::STAGED_VOID),
    ]
    .into_iter()
    .find(|(candidate, _)| *candidate == operator)
    .map(|(_, code)| code)
}
