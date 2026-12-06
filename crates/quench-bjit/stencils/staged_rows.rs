//! The staged rows of the operations no other row covers: a Number operation the planner's
//! operator tables do not name (`%`, a relation's value, `~`), `InitializeTdz`, `void`, a
//! value-form equality, and the null/undefined guard of `RequireObjectCoercible`. Each row builds
//! the staged `Operation` over the stencil's places (`DEST`, `LEFT`, `RIGHT`, `places.rs`) and runs
//! its family step (`step_number`, `step_local`, `step_value`, `step_generic`) on `StencilStage`,
//! so the semantics are the interpreter's. A row that does not complete leaves through EXIT0 with
//! the registers as they were; the planner lays the helper step after it.
//!
//! The call-out arm (`exit_here`, `words.rs`) is the leave for the operations that need an allocation, a
//! guest call or a host callout (`Throw`, `Return`, `Await`, `Yield`, `Allocate`, ...): it writes
//! nothing and leaves the registers as they came, as the call rows' exit does (`call_rows.rs`).
//!
//! The rows are heap rows: `row_catalog.rs` names their places (entry false), `build.rs` instantiates each as
//! a `heap_row!`, and `heap_rows::run` routes the `STAGED_FIRST..=STAGED_LAST` codes (`codes.rs`) to `run` below, a hit
//! hopping past the helper step the planner lays behind the row. `staged_row!` is unused: it would define a second symbol
//! for a row `heap_name` already names.

use crate::bytecode::Operand;
use crate::codes::{
    STAGED_BITWISE_NOT, STAGED_COERCIBLE, STAGED_INIT_LOCAL, STAGED_LOOSE_EQ, STAGED_LOOSE_NE,
    STAGED_RELVAL_EQ, STAGED_RELVAL_GE, STAGED_RELVAL_GT, STAGED_RELVAL_LE, STAGED_RELVAL_LT,
    STAGED_RELVAL_NE, STAGED_REMAINDER, STAGED_STRICT_EQ, STAGED_STRICT_NE, STAGED_VOID,
};
use crate::numeric::{Kind, any_double};
use crate::places::{DEST, LEFT, Places, RIGHT, finish};
use crate::stage::StencilStage;
use crate::staged::numeric::{BitwiseNotOperation, RelationValueOperation, RemainderOperation};
use crate::staged::{
    Concrete, Domain, NegativeZero, NumberOperation, Operation, Step, numeric, op_kind,
    step_generic_of, step_local_of, step_value_of,
};
use crate::vm::operations::NumberRelation;
use crate::words::{HOLE_A, Out, S, exit_here, hole};

/// The Number operation over the row's places, whether it completed.
#[inline(always)]
fn number<const KIND: u8>(frame: &mut Places, operation: NumberOperation, _: Kind<KIND>) -> bool {
    // `step_number`'s arm for a Number operation, with the variant `KIND` known (`numeric::step_of`).
    matches!(
        numeric::step_of::<KIND, _, _>(&mut Concrete::from_hole(0), frame, operation),
        Step::Value(_)
    )
}

/// The Number relation a value-form relation row of code `kind` computes: the staged relation's own variant, the one
/// table the operator rows define (`vm/operations/number_rows.rs`).
// HAND-WRITTEN [fn:stencil_hand]
// Why: maps a relation kind byte to its NumberRelation by hand, choosing the comparison each relation stencil runs.
// Delete by: the staged relation row carries its NumberRelation, so a row query in staged/numeric.rs reads it and this byte map goes.
const fn value_relation_of(kind: u8) -> NumberRelation {
    match kind {
        STAGED_RELVAL_LT => NumberRelation::LessThan,
        STAGED_RELVAL_LE => NumberRelation::LessEqual,
        STAGED_RELVAL_GT => NumberRelation::GreaterThan,
        STAGED_RELVAL_GE => NumberRelation::GreaterEqual,
        STAGED_RELVAL_EQ => NumberRelation::Equal,
        _ => NumberRelation::NotEqual,
    }
}

/// `Binary` `%` of the two operands into the destination (`NumberOperation::Remainder`): the int32
/// computation, while both operand words are ints. It leaves where its result is no int32 (a zero
/// divisor's NaN, a negative dividend's `-0`) and for a double: the binary64 remainder is libm's
/// `fmod`, a call a stencil cannot hold, so the VM's step takes the row then.
#[inline(always)]
// HAND-WRITTEN [fn:stencil_hand]
// Why: builds the Remainder number operation by hand with its operands and int32 domain instead of reading them off the row.
// Delete by: decode the Remainder row from the instruction and let its staged step run it; the stencil should only instantiate that row.
pub(crate) fn remainder_row<const D: u8, const A: u8, const B: u8>(mut frame: Places) -> Out {
    let (left, right) = (Operand::register(LEFT), Operand::register(RIGHT));
    let remainder = NumberOperation::Remainder(RemainderOperation {
        destination: DEST,
        left,
        right,
        domain: Domain::Int32,
        zero: NegativeZero::Exit,
        divisor_nonzero: false,
    });
    let done = if const { !any_double(D, A, B) } && frame.prove_ints() {
        number(&mut frame, remainder, Kind::<{ numeric::kind::REMAINDER }>)
    } else {
        false
    };
    finish(frame, done)
}

/// A relation as a value (`Binary` of `<`, `<=`, `>`, `>=`, `==`, `!=`): its Boolean into the destination
/// (`NumberOperation::RelationValue`). The destination is a frame slot (a Boolean is no int word).
#[inline(always)]
// HAND-WRITTEN [fn:stencil_hand]
// Why: builds the RelationValue number operation per relation and domain by hand, picking the comparison for its stencil.
// Delete by: a relation query on the staged RelationValue row (staged/numeric.rs) answers the domain and relation, replacing this closure.
pub(crate) fn relation_value_row<const K: u8, const D: u8, const A: u8, const B: u8>(
    mut frame: Places,
) -> Out {
    let (left, right, relation) = (
        Operand::register(LEFT),
        Operand::register(RIGHT),
        value_relation_of(K),
    );
    let value = |domain: Domain| {
        NumberOperation::RelationValue(RelationValueOperation {
            destination: DEST,
            left,
            right,
            relation,
            domain,
        })
    };
    let domain = if const { any_double(D, A, B) } || !frame.prove_ints() {
        Domain::Float64
    } else {
        Domain::Int32
    };
    let done = number(
        &mut frame,
        value(domain),
        Kind::<{ numeric::kind::RELATION_VALUE }>,
    );
    finish(frame, done)
}

/// `~` of the operand into the destination as an int32 (`NumberOperation::BitwiseNot`); a Number that is no
/// int32 leaves.
#[inline(always)]
// HAND-WRITTEN [fn:stencil_hand]
// Why: builds the BitwiseNot number operation over the left operand by hand, fixing its domain at the stencil.
// Delete by: decode the BitwiseNot row from the instruction so the staged number row owns the operand and domain choice.
pub(crate) fn bitwise_not_row(mut frame: Places) -> Out {
    let done = number(
        &mut frame,
        NumberOperation::BitwiseNot(BitwiseNotOperation {
            destination: DEST,
            source: Operand::register(LEFT),
        }),
        Kind::<{ numeric::kind::BITWISE_NOT }>,
    );
    finish(frame, done)
}

// HAND-WRITTEN [Operation InitializeLocal]
// Why: names the InitializeLocal operation by hand to write the deleted marker into a local slot for its stencil.
// Delete by: decode the InitializeLocal row from the instruction instead of constructing it, so the staged row owns the slot write.
/// `InitializeTdz` of local slot `hole 1` (`Operation::InitializeLocal`): the slot takes the deleted marker. The
/// row reads no operand place, so it is instantiated over `(MEM, MEM, MEM)` only.
#[inline(always)]
// HAND-WRITTEN [Operation InitializeLocal]
// Why: runs the local slot write by hand through a fixed zero hole concrete stage, bypassing the row's own staged step.
// Delete by: the staged step of the InitializeLocal row should drive the write, with this stencil reduced to instantiating it over memory holes.
pub(crate) fn initialize_local_row(mut frame: Places) -> Out {
    let slot = hole::<HOLE_A>() as u16;
    let done = matches!(
        step_local_of::<{ op_kind::INITIALIZE_LOCAL }, _, _>(
            &mut Concrete::from_hole(0),
            &mut frame,
            Operation::InitializeLocal { slot }
        ),
        Step::Value(_)
    );
    finish(frame, done)
}

// HAND-WRITTEN [Operation RequireObjectCoercible]
// Why: names the RequireObjectCoercible operation to test for null or undefined by hand, picking continue or leave.
// Delete by: a nullish query on the staged RequireObjectCoercible row (staged/) answers the test, not this stencil.
/// `RequireObjectCoercible` of the operand (`Operation::RequireObjectCoercible`): continues where the operand is
/// neither `null` nor `undefined` (it writes nothing); a nullish operand leaves for the helper step, which raises.
#[inline(always)]
// HAND-WRITTEN [Operation RequireObjectCoercible]
// Why: passes the operand register into the value helper by hand, so the stencil decides the nullish leave itself.
// Delete by: the staged row should own the nullish exit; the stencil keeps only the continue path through its finish call.
pub(crate) fn coercible_row(mut frame: Places) -> Out {
    let done = matches!(
        step_value_of::<{ op_kind::REQUIRE_OBJECT_COERCIBLE }, _, _>(
            &mut Concrete::from_hole(0),
            &mut frame,
            Operation::RequireObjectCoercible { register: LEFT }
        ),
        Step::Value(_)
    );
    finish(frame, done)
}

// HAND-WRITTEN [Operation Void]
// Why: names the Void operation to write undefined into the destination by hand for the stencil.
// Delete by: decode the Void row from the instruction; the undefined constant should come from the staged row through Places.
/// `void` of anything into the destination (`Operation::Void`, `undefined` as the constant). The destination is a
/// frame slot (`undefined` is no int word). Needs `Places::constant` to answer the constant (places.rs).
#[inline(always)]
// HAND-WRITTEN [Operation Void]
// Why: runs the generic step on a fixed zero hole concrete stage and tests for a value, bypassing the row's staged step.
// Delete by: the staged step of the Void row should own this, with the stencil reduced to instantiating the row over its holes.
pub(crate) fn void_row(mut frame: Places) -> Out {
    let done = matches!(
        step_generic_of::<{ op_kind::VOID }, _, _>(
            &mut Concrete::from_hole(0),
            &mut frame,
            Operation::Void { destination: DEST }
        ),
        Step::Value(_)
    );
    finish(frame, done)
}

// HAND-WRITTEN [Operation Equality]
// Why: builds the Equality operation by hand with its strict and negated flags, deciding which operand pairs stay on the stencil.
// Delete by: an operand pair fact minted at decode replaces the flag and pair choice here, and the staged Equality row owns the rest.
/// The value-form equality of the two operands (`Operation::Equality`), negated where `NEGATED`: the Boolean where the
/// two words decide it (`generic::decide`); any other pair (a string, a BigInt, an object) leaves for the VM.
/// The destination is a frame slot.
#[inline(always)]
// HAND-WRITTEN [Operation Equality]
// Why: chooses the register operands and runs the generic equality step by hand for each STRICT and NEGATED variant.
// Delete by: decode the Equality row from the instruction so this stencil only instantiates the row for each variant.
pub(crate) fn equality_row<const STRICT: bool, const NEGATED: bool>(mut frame: Places) -> Out {
    let (left, right) = (Operand::register(LEFT), Operand::register(RIGHT));
    let done = matches!(
        step_generic_of::<{ op_kind::EQUALITY }, _, _>(
            &mut Concrete::from_hole(0),
            &mut frame,
            Operation::Equality {
                destination: DEST,
                left,
                right,
                strict: STRICT,
                negated: NEGATED
            }
        ),
        Step::Value(_)
    );
    finish(frame, done)
}

/// The staged row of code `KIND` over the places `D`, `A`, `B`.
#[inline(always)]
// HAND-WRITTEN [fn:stencil_hand]
// Why: dispatches each stencil kind to its hand-written row by a const if-chain on the kind byte, choosing the row per opcode.
// Delete by: the stage dispatch in staged/stage.rs should pick the row from the staged row itself, not from this kind byte chain.
pub(crate) fn run<const KIND: u8, const D: u8, const A: u8, const B: u8>(s: S) -> Out {
    if const { KIND == STAGED_REMAINDER } {
        remainder_row::<D, A, B>(Places::new::<D, A, B>(s))
    } else if const { (STAGED_RELVAL_LT <= KIND && KIND <= STAGED_RELVAL_NE) } {
        relation_value_row::<KIND, D, A, B>(Places::new::<D, A, B>(s))
    } else if const { KIND == STAGED_BITWISE_NOT } {
        bitwise_not_row(Places::new::<D, A, B>(s))
    } else {
        state_run::<KIND, D, A, B>(s)
    }
}

/// The rows of the local, guard, `void` and equality operations, the kinds `run` routes after the Number rows.
#[inline(always)]
fn state_run<const KIND: u8, const D: u8, const A: u8, const B: u8>(s: S) -> Out {
    if const { KIND == STAGED_INIT_LOCAL } {
        initialize_local_row(Places::new::<D, A, B>(s))
    } else if const { KIND == STAGED_COERCIBLE } {
        coercible_row(Places::new::<D, A, B>(s))
    } else if const { KIND == STAGED_VOID } {
        void_row(Places::new::<D, A, B>(s))
    } else if const { KIND == STAGED_LOOSE_EQ } {
        equality_row::<false, false>(Places::new::<D, A, B>(s))
    } else if const { KIND == STAGED_LOOSE_NE } {
        equality_row::<false, true>(Places::new::<D, A, B>(s))
    } else if const { KIND == STAGED_STRICT_EQ } {
        equality_row::<true, false>(Places::new::<D, A, B>(s))
    } else if const { KIND == STAGED_STRICT_NE } {
        equality_row::<true, true>(Places::new::<D, A, B>(s))
    } else {
        exit_here(s)
    }
}
