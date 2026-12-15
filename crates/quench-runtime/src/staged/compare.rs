//! A conditional jump on a comparison of two operands (`Operation::CompareJump`, the fused
//! `JumpBinaryFalse`): each comparison is decided once over the stage, and its answer picks the
//! control edge through the frame's `branch`, so the interpreter, the lane and every other tier
//! jump on one definition. A pair the words do not decide is the VM's (`NumericFrame::general_decision`).

use crate::staged::op_kind::{KindGroup, admitted, kind_types::{CompareJumpFields, CompareJump_}};
#[path = "compare/equality.rs"]
mod equality;
#[path = "compare/instanceof.rs"]
mod instanceof;
#[path = "compare/nullish.rs"]
mod nullish;

#[cfg(not(stencil_build))]
pub(in crate::staged) use equality::{equality, stored_equality};
pub use nullish::nullish_of;

use crate::staged::CallKind;
use super::numeric::OperandObservation;
use super::{ArithFrame, Domain, GeneralBinary, NumericStage, Operation, Step};
use crate::bytecode::Operand;
#[cfg(not(stencil_build))]
use crate::bytecode::WideInstruction;
use crate::vm::operations::{
    BINARY_OP_VALUE_EQUAL, BINARY_OP_VALUE_NOT_EQUAL, NumberBitwise, NumberRelation,
    equality_binary_operator, equality_operator,
};
use crate::{Value, ValueType};
use super::ArenaStage;

/// The `instanceof` operator.
pub const INSTANCEOF_OPERATOR: u32 = crate::vm::operations::binary_operator::Instanceof;

/// The `in` operator.
pub const IN_OPERATOR: u32 = crate::vm::operations::binary_operator::In;

/// What a `CompareJump` compares.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Comparison {
    /// A Number relation of two operands the frame proves Numbers, in the `domain` it proves (the
    /// decode names the widest, `Float64`): statically where its facts do, else by the tag test
    /// `NumericFrame::number_operand` makes once at the miss edge, so an operand that is no Number
    /// leaves the row.
    Relation {
        relation: NumberRelation,
        domain: Domain,
    },
    /// `==` or `===` (`strict`), negated for `!=` and `!==`, of operands of any type: the words
    /// decide the common pairs and the VM the rest.
    Equality { strict: bool, negated: bool },
    /// Value equality without implicit JS coercions (`BINARY_OP_VALUE_EQUAL` / `NOT_EQUAL`),
    /// negated when unequal.
    ValueEquality { negated: bool },
    /// `==` or `===` (`strict`), negated for `!=` and `!==`, of the tested operand (the row's
    /// `left`) and `expected`, a constant the tier proved the other operand is: a tag decides it,
    /// and the register's type where it already does.
    Nullish {
        expected: ValueType,
        strict: bool,
        negated: bool,
    },
    /// The truth of a bitwise operator's result of two Numbers (`if (flags & MASK)`): its int32
    /// bits are nonzero, so the Number the operator would make is never made.
    Bitwise(NumberBitwise),
    /// `===` or `!==` (`negated`) of the tested operand (the row's `left`) and the Boolean
    /// `expected`: a Boolean has one encoding, so identity decides it.
    // No decode makes it since the boolean-constant jump handler went with
    // specialize_register_operands; the lane re-adopts it at the Ir pass (a constant-operand
    // decode that sees the constant's kind).
    Boolean { expected: bool, negated: bool },
    /// `value instanceof constructor` of two registers: its prototype-chain walk is no word test,
    /// so the VM decides it (`NumericFrame::general_decision`), guest code (`@@hasInstance`, a proxy) included.
    Instanceof,
    /// `key in object` of two registers: no word decides it, so the VM does (`NumericFrame::general_decision`,
    /// `Vm::plain_in` for an ordinary object). The decode leaves `in` as `Operator`; a tier that
    /// has the VM's residual names it (`Comparison::by_vm`).
    Membership,
    /// A relation (`<`, `<=`, `>`, `>=`) of operands a tier proved are not both Numbers (a string
    /// constant): the VM's decision by its own operator (`NumericFrame::general_decision`, `Vm::string_relation`),
    /// which leaves the row where a conversion would run guest code. The decode never names it.
    Decided(u32),
    /// Any other operator (`in` to a tier with no VM): no Number relation names it, so a tier
    /// decides it by the operator, and the step is `Unresolved` for the interpreter's exact path.
    Operator(u32),
}

impl Comparison {
    /// The binary operator the VM decides this comparison by; `None` for a Number relation,
    /// which no VM step decides.
    pub fn operator(self) -> Option<u32> {
        match self {
            Self::Relation { .. }
            | Self::Nullish { .. }
            | Self::Boolean { .. }
            | Self::Bitwise(_) => None,
            Self::Equality { strict, negated } => Some(equality_binary_operator(strict, negated)),
            Self::ValueEquality { negated } => Some(value_equality_operator(negated)),
            Self::Instanceof => Some(INSTANCEOF_OPERATOR),
            Self::Membership => Some(IN_OPERATOR),
            Self::Decided(operator) | Self::Operator(operator) => Some(operator),
        }
    }

    #[cfg(not(stencil_build))]
    /// The comparison `operator` names (a `JumpBinaryFalse`'s operator field): the widest Number
    /// relation, an equality, a bitwise test, `instanceof`, else the operator itself. A tier with
    /// more facts than the operator narrows it (the observed Numbers, the proved domain).
    #[inline(always)]
    pub fn of_operator(operator: u32) -> Self {
        equality_operator(operator)
            .map(|(strict, negated)| Self::Equality { strict, negated })
            .or_else(|| (operator == BINARY_OP_VALUE_EQUAL).then_some(Self::ValueEquality { negated: false }))
            .or_else(|| (operator == BINARY_OP_VALUE_NOT_EQUAL).then_some(Self::ValueEquality { negated: true }))
            .or_else(|| {
                NumberRelation::from_operator(operator).map(|relation| Self::Relation {
                    relation,
                    domain: Domain::Float64,
                })
            })
            .or_else(|| NumberBitwise::from_operator(operator).map(Self::Bitwise))
            .or_else(|| (operator == INSTANCEOF_OPERATOR).then_some(Self::Instanceof))
            .unwrap_or(Self::Operator(operator))
    }

    /// The comparison where the VM's residual decides what no word does: `in`, which the decode
    /// leaves as an operator, is `Membership`; every other comparison is itself.
    pub const fn by_vm(self) -> Self {
        match self {
            Self::Operator(IN_OPERATOR) => Self::Membership,
            comparison => comparison,
        }
    }

    /// Whether deciding it may run guest code (a conversion, a trap), which retires what a
    /// tier proved of objects: every comparison but a Number relation, a bitwise test of Numbers,
    /// a nullish test and a strict equality.
    pub const fn runs_guest_code(self) -> bool {
        !matches!(
            self,
            Self::Relation { .. }
                | Self::Bitwise(_)
                | Self::Nullish { .. }
                | Self::Boolean { .. }
                | Self::Equality { strict: true, .. }
                | Self::Decided(_)
        )
    }
}

#[cfg(not(stencil_build))]
impl<W, P> Operation<W, P> {
    #[cfg(not(stencil_build))]
    /// The `JumpBinaryFalse` row: it jumps where the comparison fails. Inlined into the row,
    /// which decodes its record on every run.
    #[inline(always)]
    pub(super) fn decode_compare(instruction: WideInstruction) -> Self {
        let comparison = Comparison::of_operator(instruction.binary_operator_field());
        Self::CompareJump {
            comparison,
            left: instruction.operand_b(),
            right: instruction.operand_c(),
            negate: true,
        }
    }
}

/// Run the comparison jump `operation`: the edge its answer takes, or `Unresolved` where the
/// tier decides the comparison itself.
#[inline(always)]
pub(super) fn step_of<KIND: KindGroup, S: NumericStage + ArenaStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    let Some(CompareJumpFields {
        comparison,
        left,
        right,
        negate,
    }) = admitted::<KIND, CompareJump_, _, _>(operation)
    else {
        return Step::Unresolved;
    };
    let holds = match outcome(stage, frame, comparison, [left, right], negate) {
        // A numeric relation already observed its binary64 path. Its int32 path
        // established both tags, so the branch has nothing more to record.
        Some(holds) if matches!(comparison, Comparison::Relation { .. }) => holds,
        answer => {
            // Keep the miss in the row. A closure here spills the interpreter
            // frame on every int32 hit to pass it to the cold arm.
            let holds = match answer {
                Some(holds) => holds,
                None => match by_vm(stage, frame, comparison, [left, right]) {
                    Some(holds) => holds,
                    None => return Step::Unresolved,
                },
            };
            frame.observe_operands(stage, [left, right], OperandObservation::GeneralComparison);
            holds
        }
    };
    let taken = if negate { stage.not(holds) } else { holds };
    Step::Control(frame.branch(stage, taken))
}

/// Whether `comparison` of `operands` holds, for a jump that `negate`s it; `None` where only the
/// interpreter decides it.
#[inline(always)]
fn outcome<S: NumericStage + ArenaStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    comparison: Comparison,
    [left, right]: [Operand; 2],
    negate: bool,
) -> Option<S::Cond> {
    match comparison {
        Comparison::Relation { relation, domain } => {
            super::numeric::relation_holds(stage, frame, left, right, relation, domain)
        }
        Comparison::Equality { strict, negated } => {
            // The edges' facts hold however the pair is decided: by the words here or by the VM after.
            nullish::refine_equality(stage, frame, [left, right], (strict, negated), negate)
                .or_else(|| equality::equality(stage, frame, [left, right], (strict, negated)))
        }
        Comparison::ValueEquality { negated } => {
            // Non-coercing equality matches only the tested nullish kind.
            nullish::refine_equality(stage, frame, [left, right], (true, negated), negate)
                .or_else(|| equality::value_equality(stage, frame, [left, right], negated))
        }
        Comparison::Nullish {
            expected,
            strict,
            negated,
        } => nullish::nullish_outcome(stage, frame, left, (expected, strict, negated), negate),
        Comparison::Boolean { expected, negated } => {
            identity_flagged(stage, frame, left, Value::boolean(expected), negated)
        }
        Comparison::Bitwise(operation) => bitwise(stage, frame, [left, right], operation),
        Comparison::Instanceof => instanceof::instanceof(stage, frame, [left, right]),
        Comparison::Membership => decided_by_vm(stage, frame, [left, right], IN_OPERATOR),
        Comparison::Decided(operator) => decided_by_vm(stage, frame, [left, right], operator),
        Comparison::Operator(_) => None,
    }
}

/// Whether `comparison` of `[left, right]` holds where the words leave it, as the VM decides it
/// (`NumericFrame::general_decision`), where the frame takes the general operators
/// (`NumericFrame::general_operators`). A comparison of two registers the VM already decided (`decided_by_vm`) is
/// no second ask. `None` where the frame keeps declining.
#[inline(always)]
fn by_vm<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    comparison: Comparison,
    [left, right]: [Operand; 2],
) -> Option<S::Cond> {
    if !frame.general_operators() {
        return None;
    }
    by_vm_operator(stage, frame, comparison, [left, right])
}

/// No stencil frame takes the VM's general operators, and the stencil build has no parser's operator codes.
#[cfg(stencil_build)]
#[inline]
fn by_vm_operator<S: NumericStage, F: ArithFrame<S>>(
    _stage: &mut S,
    _frame: &mut F,
    _comparison: Comparison,
    _operands: [Operand; 2],
) -> Option<S::Cond> {
    None
}

/// `by_vm` of a frame that takes the VM's general operators: the VM decides the comparison the words left.
/// In line: the frame's step answers a binary call by its words, with no frame handed over (`vm_step`).
#[cfg(not(stencil_build))]
#[inline(always)]
fn by_vm_operator<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    comparison: Comparison,
    [left, right]: [Operand; 2],
) -> Option<S::Cond> {
    let both_registers = left.register_index().is_some() && right.register_index().is_some();
    let operator = by_vm_operator_code(comparison, both_registers)?;
    vm_decision(stage, frame, GeneralBinary { operator, left, right })
}

/// The VM's operator for `comparison` the words leave: a relation's, an equality's, a bitwise test's, or the
/// operator itself. A comparison of two registers the VM already decided (`decided_by_vm`) is none.
#[cfg(not(stencil_build))]
fn by_vm_operator_code(comparison: Comparison, both_registers: bool) -> Option<u32> {
    Some(match comparison {
        Comparison::Relation { relation, .. } => relation.code(),
        Comparison::Operator(operator) => operator,
        Comparison::Instanceof | Comparison::Membership | Comparison::Decided(_)
            if !both_registers =>
        {
            comparison.operator()?
        }
        Comparison::Equality { strict, negated } => equality_binary_operator(strict, negated),
        Comparison::ValueEquality { negated } => value_equality_operator(negated),
        Comparison::Bitwise(operation) => operation.binary_operator(),
        Comparison::Relation { .. } |
        Comparison::Nullish { .. } |
        Comparison::Boolean { .. } |
        Comparison::Instanceof { .. } |
        Comparison::Membership { .. } |
        Comparison::Decided { .. } |
        Comparison::Operator { .. } => return None,
    })
}

pub(in crate::staged) const fn value_equality_operator(negated: bool) -> u32 {
    if negated {
        BINARY_OP_VALUE_NOT_EQUAL
    } else {
        BINARY_OP_VALUE_EQUAL
    }
}

/// The VM's decision of `binary` (a comparison the words leave): whether it holds.
#[inline(always)]
fn vm_decision<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    binary: GeneralBinary,
) -> Option<S::Cond> {
    let decision = vm_word(stage, frame, binary)?;
    Some(stage.eq_imm(decision, Value::TRUE.to_bits()))
}

/// The canonical boolean the VM decides for `binary`, where it decides it; `None` leaves the row. In line: a call
/// that took the frame would make every row build its whole frame in memory before its hit test; the frame's
/// own decision puts out of line only what it runs over values (`ArithFrame::general_decision`).
#[inline(always)]
fn vm_word<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    binary: GeneralBinary,
) -> Option<S::Word> {
    // The VM's comparison may run valueOf/toString (Guest) and reads its operands' heap cells; it allocates nothing.
    stage.call(CallKind::Guest);
    stage.heap_read();
    frame.general_decision(stage, binary).map(|(word, _)| word)
}

/// The VM's decision of `left operator right` of two registers; `None` where an operand is no register.
fn register_decision([left, right]: [Operand; 2], operator: u32) -> Option<GeneralBinary> {
    left.register_index()?;
    right.register_index()?;
    Some(GeneralBinary { operator, left, right })
}

/// Whether `left operator right` holds, as the VM decides it; `None` where an operand is no
/// register or the frame has no VM to ask.
#[inline(always)]
fn decided_by_vm<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operands: [Operand; 2],
    operator: u32,
) -> Option<S::Cond> {
    vm_decision(stage, frame, register_decision(operands, operator)?)
}

/// What Static facts say of a comparison's two operands (`NumericFrame::static_operands`): two numbers of
/// one domain, which a relation or an equality compares in it (rule 1, fact elimination: no tag is read), or two
/// words of one type compared by identity (addresses and `null`, booleans). Operands of one such type compare
/// the same loosely as strictly, so the facts decide both equalities.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PairFact {
    Number(Domain),
    /// Boolean literals and computed predicates may use different encodings.
    Boolean,
    Identity,
    /// A pair of texts or a pointer and an absence sentinel. A comparison
    /// with a sentinel never needs the contents or an object equality hook.
    Pointer,
    /// Two numbers each of which may be `undefined` or `null` instead: an equality compares them as numbers, or as
    /// absent values, which no number equals (`NumericFrame::absent_equal`).
    Absent,
}

/// The representation of a compared operand's word, as a frame names it: a Number of either domain, an absent-capable
/// Number (an int32-or-absent word, `Optional`, or a Number-or-undefined binary64, `MaybeNumber`), a word, a byte, or
/// none the pair's facts can decide (`Other`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Held {
    Int32,
    Float64,
    Optional,
    MaybeNumber,
    Word,
    Byte,
    Other,
}

/// The `PairFact` the operands' representations decide: two Numbers of one domain (int32 where both are int32), or,
/// where `absent_equal` or both may be absent, two absent-capable Numbers (`Absent`); two words or two bytes by identity.
pub fn pair_fact(left: Held, right: Held, absent_equal: bool) -> Option<PairFact> {
    let number = |held: Held| matches!(held, Held::Int32 | Held::Float64 | Held::Optional | Held::MaybeNumber);
    let absent = |held: Held| matches!(held, Held::Optional | Held::MaybeNumber);
    // Converting two absent-capable Numbers to binary64 would make two
    // missing values compare as NaNs. Equality must retain their kinds.
    if (absent(left) && absent(right)) || (absent_equal && number(left) && number(right)) {
        return Some(PairFact::Absent);
    }
    match left {
        Held::Int32 if right == Held::Int32 => Some(PairFact::Number(super::Domain::Int32)),
        Held::Int32 | Held::Float64 | Held::Optional if number(right) => {
            Some(PairFact::Number(super::Domain::Float64))
        }
        Held::Word if right == Held::Word => Some(PairFact::Identity),
        Held::Byte if right == Held::Byte => Some(PairFact::Boolean),
        Held::Int32 | Held::Float64 | Held::Optional | Held::Word | Held::Byte | Held::Other => None,
    }
}

/// The equality of `[left, right]` as their facts decide it (`PairFact`), for the flags of its row: the
/// instance those flags name (`statically_equal`).
#[cfg(not(stencil_build))]
#[inline(always)]
fn statically_equal_flags<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operands: [Operand; 2],
    fact: PairFact,
    (strict, negated): (bool, bool),
) -> Option<S::Cond> {
    match (strict, negated) {
        (false, false) => statically_equal::<S, F, false, false>(stage, frame, operands, fact),
        (false, true) => statically_equal::<S, F, false, true>(stage, frame, operands, fact),
        (true, false) => statically_equal::<S, F, true, false>(stage, frame, operands, fact),
        (true, true) => statically_equal::<S, F, true, true>(stage, frame, operands, fact),
    }
}

/// The equality of `[left, right]` as their facts decide it (`PairFact`), not for `NEGATED`.
#[cfg(not(stencil_build))]
#[inline(always)]
fn statically_equal<S: NumericStage, F: ArithFrame<S>, const STRICT: bool, const NEGATED: bool>(
    stage: &mut S,
    frame: &mut F,
    [left, right]: [Operand; 2],
    fact: PairFact,
) -> Option<S::Cond> {
    let equal = match fact {
        PairFact::Number(domain) => {
            let relation = if NEGATED {
                NumberRelation::NotEqual
            } else {
                NumberRelation::Equal
            };
            return super::numeric::relation_holds(stage, frame, left, right, relation, domain);
        }
        PairFact::Boolean => {
            let a = equality::boolean_word(stage, frame, left)?;
            let b = equality::boolean_word(stage, frame, right)?;
            stage.eq(a, b)
        }
        PairFact::Identity => {
            let a = frame.operand_word(stage, left)?;
            let b = frame.operand_word(stage, right)?;
            stage.eq(a, b)
        }
        PairFact::Pointer => {
            // Equality of text values reads both strings' storage.
            stage.heap_read();
            frame.pointer_equal(stage, [left, right], STRICT)?
        }
        PairFact::Absent => frame.absent_equal(stage, [left, right], STRICT)?,
    };
    Some(if NEGATED { stage.not(equal) } else { equal })
}

/// `identity` of the instance `negated` names.
#[inline(always)]
fn identity_flagged<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    tested: Operand,
    expected: Value,
    negated: bool,
) -> Option<S::Cond> {
    if negated {
        identity::<S, F, true>(stage, frame, tested, expected)
    } else {
        identity::<S, F, false>(stage, frame, tested, expected)
    }
}

/// Whether the tested operand is the one-encoding constant `expected` (not, for `NEGATED`), by
/// identity.
#[inline(always)]
fn identity<S: NumericStage, F: ArithFrame<S>, const NEGATED: bool>(
    stage: &mut S,
    frame: &mut F,
    tested: Operand,
    expected: Value,
) -> Option<S::Cond> {
    let word = frame.operand_word(stage, tested)?;
    let same = stage.eq_imm(word, expected.to_bits());
    Some(if NEGATED { stage.not(same) } else { same })
}

/// Whether the bits `operation` makes of the operands' ToInt32 are nonzero (`if (flags & MASK)`).
/// An operand that is no Number leaves the row.
#[inline(always)]
fn bitwise<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    [left, right]: [Operand; 2],
    operation: NumberBitwise,
) -> Option<S::Cond> {
    let miss = frame.miss();
    let (left, right) = (
        super::numeric::bitwise_word(stage, frame, left, miss)?.word(),
        super::numeric::bitwise_word(stage, frame, right, miss)?.word(),
    );
    let bits = stage.int_bitwise(operation, left, right);
    let zero = stage.i32_is_zero(bits);
    Some(stage.not(zero))
}

#[cfg(test)]
mod tests;
