//! The Wasm i32 conditional jumps and the fused add-and-jump, as staged rows (`Decoder::WasmJump`).
//!
//! A Wasm i32 is an untagged int32 in its slot, so every operand is read as an int32 word
//! (`NumericFrame::int_operand`), and the jump's edge is the frame's `branch`. The comparisons are
//! the i32 operators of `staged::wasm` (`I32BinaryOperator`), written once over `Stage` primitives:
//! an unsigned order is `ult`, and a signed order is the unsigned order of the words with their sign
//! bits flipped. A tier that proves no int32 operand leaves the row (`Step::Unresolved`) to the
//! general step, which runs the Wasm operator.

use crate::staged::ArenaStage;
use super::{NumericFrame, NumericStage, Stage, Step};
#[cfg(not(stencil_build))]
use crate::bytecode::{WasmJumpRoute, WideInstruction};
use crate::bytecode::{Operand, Register};
#[cfg(not(stencil_build))]
use crate::wasm::integer::I32BinaryOperator;

/// The int32 sign bit, flipped to order signed words as unsigned ones.
const SIGN_FLIP_WORD: u64 = 0x8000_0000;

/// The low 32 bits of a word, the int32 word a jump's sum keeps.
const WORD32_MASK: u64 = 0xffff_ffff;

/// An i32 comparison: its relation, and for an order whether it compares signed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum WasmRelation {
    Equal,
    NotEqual,
    Less { signed: bool },
    Greater { signed: bool },
    LessEqual { signed: bool },
    GreaterEqual { signed: bool },
}

impl WasmRelation {
    /// The relation `operator` names, where it is a comparison.
    #[cfg(not(stencil_build))]
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn of(operator: I32BinaryOperator) -> Option<Self> {
        Some(match operator {
            I32BinaryOperator::Equal => Self::Equal,
            I32BinaryOperator::NotEqual => Self::NotEqual,
            I32BinaryOperator::LessSigned => Self::Less { signed: true },
            I32BinaryOperator::LessUnsigned => Self::Less { signed: false },
            I32BinaryOperator::GreaterSigned => Self::Greater { signed: true },
            I32BinaryOperator::GreaterUnsigned => Self::Greater { signed: false },
            _ => return Self::of_inclusive(operator),
        })
    }

    /// The `of` relations that include equality: the `<=` and `>=` comparisons.
    #[cfg(not(stencil_build))]
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn of_inclusive(operator: I32BinaryOperator) -> Option<Self> {
        Some(match operator {
            I32BinaryOperator::LessEqualSigned => Self::LessEqual { signed: true },
            I32BinaryOperator::LessEqualUnsigned => Self::LessEqual { signed: false },
            I32BinaryOperator::GreaterEqualSigned => Self::GreaterEqual { signed: true },
            I32BinaryOperator::GreaterEqualUnsigned => Self::GreaterEqual { signed: false },
            _ => return None,
        })
    }
}

/// The right operand of a comparison: a register, or the 16-bit constant an immediate form carries,
/// sign-extended.
pub(crate) type WasmRight = super::wasm_operation::Operand<i32>;

/// A Wasm i32 jump: where its edge goes, and what it writes first.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum WasmJump {
    /// Jumps where `left` relates to `right` (`WasmJumpI32*`, and their immediate forms).
    Compare {
        relation: WasmRelation,
        left: Register,
        right: WasmRight,
    },
    /// Jumps where register `register` is nonzero, or where it is zero when not `nonzero`
    /// (`WasmJumpI32NonZero`, `WasmJumpI32Zero`).
    Test { register: Register, nonzero: bool },
    /// Defines `destination` with `source` plus `addend`, then jumps where the sum is nonzero
    /// (`WasmI32AddImmediateJumpNonZero`).
    AddNonZero {
        destination: Register,
        source: Register,
        addend: i32,
    },
}

impl WasmJump {
    /// The i32 jump `instruction` is, from its record's operands (`a`, `b`, `c`): a comparison's
    /// right operand is `b` (a register, or a signed constant for an immediate form), and an add's
    /// addend is `c`.
    #[cfg(not(stencil_build))]
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn decode(instruction: WideInstruction) -> Option<Self> {
        let op = instruction.op();
        Some(match op.wasm_jump_route() {
            WasmJumpRoute::CompareRegister => Self::Compare {
                relation: WasmRelation::of(I32BinaryOperator::from_jump_op(op)?)?,
                left: instruction.register_a(),
                right: WasmRight::Register(instruction.register_b()),
            },
            WasmJumpRoute::CompareImmediate => Self::Compare {
                relation: WasmRelation::of(I32BinaryOperator::from_immediate_jump_op(op)?)?,
                left: instruction.register_a(),
                right: WasmRight::Constant(i32::from(instruction.b() as i16)),
            },
            WasmJumpRoute::TestZero => Self::Test {
                register: instruction.register_a(),
                nonzero: false,
            },
            WasmJumpRoute::TestNonZero => Self::Test {
                register: instruction.register_a(),
                nonzero: true,
            },
            WasmJumpRoute::AddNonZero => Self::AddNonZero {
                destination: instruction.register_a(),
                source: instruction.register_b(),
                addend: i32::from(instruction.c() as i16),
            },
            WasmJumpRoute::None => return None,
        })
    }
}

/// The unsigned order of `word` with its sign bit flipped: the signed order of the int32 words.
/// `word` is zero-extended, so the flip and the 32-bit mask are one add and one and.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn signed_key<S: Stage>(stage: &mut S, word: S::Word) -> S::Word {
    let flipped = stage.add_imm(word, SIGN_FLIP_WORD);
    stage.and_imm(flipped, WORD32_MASK)
}

/// The two words an order compares: as they are, or with their sign bits flipped where `signed`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn order_keys<S: Stage>(
    stage: &mut S,
    signed: bool,
    left: S::Word,
    right: S::Word,
) -> (S::Word, S::Word) {
    if signed {
        let left = signed_key(stage, left);
        let right = signed_key(stage, right);
        (left, right)
    } else {
        (left, right)
    }
}

/// Whether two zero-extended int32 words are equal.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn equal<S: Stage>(stage: &mut S, left: S::Word, right: S::Word) -> S::Cond {
    let below = stage.ult(left, right);
    let above = stage.ult(right, left);
    let apart = stage.any(below, above);
    stage.not(apart)
}

/// `left relation right` on zero-extended int32 words, as a condition.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn relate<S: ArenaStage>(
    stage: &mut S,
    relation: WasmRelation,
    left: S::Word,
    right: S::Word,
) -> S::Cond {
    match relation {
        WasmRelation::Equal => equal(stage, left, right),
        WasmRelation::NotEqual => {
            let same = equal(stage, left, right);
            stage.not(same)
        }
        WasmRelation::Less { signed } => {
            let (left, right) = order_keys(stage, signed, left, right);
            stage.ult(left, right)
        }
        WasmRelation::Greater { signed } => {
            let (left, right) = order_keys(stage, signed, left, right);
            stage.ult(right, left)
        }
        WasmRelation::LessEqual { signed } => {
            let (left, right) = order_keys(stage, signed, left, right);
            let above = stage.ult(right, left);
            stage.not(above)
        }
        WasmRelation::GreaterEqual { signed } => {
            let (left, right) = order_keys(stage, signed, left, right);
            let below = stage.ult(left, right);
            stage.not(below)
        }
    }
}

/// `jump` on `frame`: its operands read as int32s, its result written where it defines one, and
/// its edge taken from the condition. An operand the frame cannot read as an int32 leaves the row.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    jump: WasmJump,
) -> Step<S::Word, F::Control> {
    match jump {
        WasmJump::Compare {
            relation,
            left,
            right,
        } => compare_jump(stage, frame, relation, left, right),
        WasmJump::Test { register, nonzero } => test_jump(stage, frame, register, nonzero),
        WasmJump::AddNonZero {
            destination,
            source,
            addend,
        } => add_jump(stage, frame, destination, source, addend),
    }
}

/// The int32 word `register` holds on `frame`, read at its `miss` edge; `None` where the frame
/// cannot read it as an int32.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn int_word<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    miss: S::Miss,
    register: Register,
) -> Option<S::Word> {
    frame
        .int_operand(stage, Operand::register(register), miss)
        .map(super::Int32::word)
}

/// `Compare`: the relation of the two int32 operands, the edge taken where it holds.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn compare_jump<S: NumericStage + ArenaStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    relation: WasmRelation,
    left: Register,
    right: WasmRight,
) -> Step<S::Word, F::Control> {
    let miss = frame.miss();
    let Some(left) = int_word(stage, frame, miss, left) else {
        return Step::Unresolved;
    };
    let right = match right {
        WasmRight::Register(register) => {
            let Some(right) = int_word(stage, frame, miss, register) else {
                return Step::Unresolved;
            };
            right
        }
        WasmRight::Constant(constant) => stage.constant(u64::from(constant as u32)),
    };
    let taken = relate(stage, relation, left, right);
    Step::Control(frame.branch(stage, taken))
}

/// `Test`: the edge taken where the register's word is nonzero (or zero, when not `nonzero`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn test_jump<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    register: Register,
    nonzero: bool,
) -> Step<S::Word, F::Control> {
    let miss = frame.miss();
    let Some(word) = int_word(stage, frame, miss, register) else {
        return Step::Unresolved;
    };
    let zero = stage.eq_imm(word, 0u64);
    let taken = if nonzero { stage.not(zero) } else { zero };
    Step::Control(frame.branch(stage, taken))
}

/// `AddNonZero`: the sum of `source` and `addend` defines `destination`, the edge taken where the
/// sum is nonzero.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn add_jump<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    source: Register,
    addend: i32,
) -> Step<S::Word, F::Control> {
    let miss = frame.miss();
    let Some(word) = int_word(stage, frame, miss, source) else {
        return Step::Unresolved;
    };
    let addend = stage.constant(u64::from(addend as u32));
    let sum = stage.add(word, addend);
    let sum = stage.and_imm(sum, WORD32_MASK);
    let value = frame.int_result(stage, sum);
    let fact = frame.int_fact();
    frame.write(stage, destination, value, fact);
    let zero = stage.eq_imm(sum, 0u64);
    let taken = stage.not(zero);
    Step::Control(frame.branch(stage, taken))
}

/// A Wasm branch table (`WasmBranchTable`): the i32 selector in `index` picks one of `entries`
/// jump records that follow the table record; the last entry is the default, which every selector
/// past it takes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct BranchTable {
    pub(crate) index: Register,
    /// The entry count: the record's case count plus the default.
    pub(crate) entries: u32,
}

impl BranchTable {
    /// The table `instruction` is: its selector is `a`, and its immediate counts the cases before
    /// the default (`branch_table_entries`), so the entries are that count plus one.
    #[cfg(not(stencil_build))]
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn decode(instruction: WideInstruction) -> Option<Self> {
        if !super::wasm_branch_table(instruction.op()) {
            return None;
        }
        Some(Self {
            index: instruction.register_a(),
            entries: instruction.imm().checked_add(1)?,
        })
    }
}

/// `table` on `frame`: its selector read as an int32, and the entry it picks (`Frame::branch_table`,
/// which clamps it to the default). A selector the frame cannot read as an int32 leaves the row.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn branch_table<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    table: BranchTable,
) -> Step<S::Word, F::Control> {
    let miss = frame.miss();
    let Some(index) = frame
        .int_operand(stage, Operand::register(table.index), miss)
        .map(super::Int32::word)
    else {
        return Step::Unresolved;
    };
    match frame.branch_table(stage, index, table.entries) {
        Some(edge) => Step::Control(edge),
        None => Step::Unresolved,
    }
}
