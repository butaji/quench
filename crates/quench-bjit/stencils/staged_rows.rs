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
//! The generator projects staged heap codes directly to `run` and hops past the helper
//! step on a hit. They retain their original heap names and operand layout.

use std::marker::PhantomData;
use crate::places_number::number_step;
use crate::bytecode::Operand;
use crate::codes::{
    STAGED_BITWISE_NOT, STAGED_COERCIBLE, STAGED_INIT_LOCAL, STAGED_LOOSE_EQ, STAGED_LOOSE_NE,
    STAGED_RELVAL_LT, STAGED_RELVAL_NE, STAGED_REMAINDER, STAGED_STRICT_EQ, STAGED_STRICT_NE,
    STAGED_VALUE_EQ, STAGED_VALUE_NE, STAGED_VOID, any_double,
};
use crate::places::{DEST, LEFT, Places, RIGHT, finish};
use crate::staged::numeric::{BitwiseNotOperation, RemainderOperation};
use crate::staged::stencil_rows::{
    step_coercible_of, step_equality_of, step_initialize_local_of, step_relation_value_of,
    step_value_equality_of, step_void_of,
};
use crate::staged::{Concrete, Domain, NegativeZero, NumberOperation, Step, numeric, op_kind};
use crate::words::{HOLE_A, Out, S, exit_here, hole};

/// `Binary` `%` of the two operands into the destination (`NumberOperation::Remainder`): the int32
/// computation, while both operand words are ints. It leaves where its result is no int32 (a zero
/// divisor's NaN, a negative dividend's `-0`) and for a double: the binary64 remainder is libm's
/// `fmod`, a call a stencil cannot hold, so the VM's step takes the row then.
#[inline(always)]
pub(crate) fn remainder_row<const D: u8, const A: u8, const B: u8>(mut frame: Places) -> Out {
    let (left, right) = (Operand::register(LEFT), Operand::register(RIGHT));
    let remainder = NumberOperation::Remainder(RemainderOperation {
        destination: DEST,
        left,
        right,
        domain: Domain::Int32,
        zero: NegativeZero::Exit,
        divisor_nonzero: false,
        mode: crate::staged::ArithmeticMode::Canonical,
    });
    let done = if const { !any_double(D, A, B) } && frame.prove_ints() {
        number_step(&mut frame, remainder, PhantomData::<numeric::kind::Remainder_>).is_some()
    } else {
        false
    };
    finish(frame, done)
}

/// A relation as a value (`Binary` of `<`, `<=`, `>`, `>=`, `==`, `!=`): its Boolean into the destination, in the
/// domain the row's places prove. The destination is a frame slot (a Boolean is no int word).
#[inline(always)]
pub(crate) fn relation_value_row<const K: u8, const D: u8, const A: u8, const B: u8>(
    mut frame: Places,
) -> Out {
    let domain = if const { any_double(D, A, B) } {
        Domain::Float64
    } else if frame.prove_ints() {
        Domain::Int32
    } else {
        Domain::Float64
    };
    let done = matches!(
        step_relation_value_of::<numeric::kind::RelationValue_, _, _>(
            &mut Concrete::from_hole(0),
            &mut frame,
            K,
            DEST,
            (LEFT, RIGHT),
            domain,
        ),
        Step::Value(_)
    );
    finish(frame, done)
}

/// `~` of the operand into the destination as an int32 (`NumberOperation::BitwiseNot`); a Number that is no
/// int32 leaves.
#[inline(always)]
pub(crate) fn bitwise_not_row(mut frame: Places) -> Out {
    let done = number_step(
        &mut frame,
        NumberOperation::BitwiseNot(BitwiseNotOperation {
            destination: DEST,
            source: Operand::register(LEFT),
        }),
        PhantomData::<numeric::kind::BitwiseNot_>,
    ).is_some();
    finish(frame, done)
}

/// `InitializeTdz` of local slot `hole 1` (`InitializeLocal`): the slot takes the deleted marker. The
/// row reads no operand place, so it is instantiated over `(MEM, MEM, MEM)` only.
#[inline(always)]
pub(crate) fn initialize_local_row(mut frame: Places) -> Out {
    let slot = hole::<HOLE_A>() as u16;
    let done = matches!(
        step_initialize_local_of::<op_kind::kind_types::InitializeLocal_, _, _>(
            &mut Concrete::from_hole(0),
            &mut frame,
            slot,
        ),
        Step::Value(_)
    );
    finish(frame, done)
}

/// `RequireObjectCoercible` of the operand: continues where the operand is neither `null` nor `undefined` (it
/// writes nothing); a nullish operand leaves for the helper step, which raises.
#[inline(always)]
pub(crate) fn coercible_row(mut frame: Places) -> Out {
    let done = matches!(
        step_coercible_of::<op_kind::kind_types::RequireObjectCoercible_, _, _>(
            &mut Concrete::from_hole(0),
            &mut frame,
            LEFT,
        ),
        Step::Value(_)
    );
    finish(frame, done)
}

/// `void` of anything into the destination (`undefined` as the constant). The destination is a
/// frame slot (`undefined` is no int word). Needs `Places::constant` to answer the constant (places.rs).
#[inline(always)]
pub(crate) fn void_row(mut frame: Places) -> Out {
    let done = matches!(
        step_void_of::<op_kind::kind_types::Void_, _, _>(&mut Concrete::from_hole(0), &mut frame, DEST),
        Step::Value(_)
    );
    finish(frame, done)
}

/// The value-form equality of the two operands, negated where `NEGATED`: the Boolean where the
/// two words decide it (`generic::decide`); any other pair (a string, a BigInt, an object) leaves for the VM.
/// The destination is a frame slot.
#[inline(always)]
pub(crate) fn equality_row<const STRICT: bool, const NEGATED: bool>(mut frame: Places) -> Out {
    let done = matches!(
        step_equality_of::<op_kind::kind_types::Equality_, STRICT, NEGATED, _, _>(
            &mut Concrete::from_hole(0),
            &mut frame,
            DEST,
            (LEFT, RIGHT),
        ),
        Step::Value(_)
    );
    finish(frame, done)
}

/// Lua value-equality row (`BINARY_OP_VALUE_EQUAL`, or `_NOT_EQUAL` when `NEGATED`): inline Numbers and
/// non-matching primitives settle in registers; distinct heap cells leave to the VM.
#[inline(always)]
pub(crate) fn value_equality_row<const NEGATED: bool>(mut frame: Places) -> Out {
    let done = matches!(
        step_value_equality_of::<NEGATED, _, _>(
            &mut Concrete::from_hole(0),
            &mut frame,
            DEST,
            LEFT,
            RIGHT,
        ),
        Step::Value(_)
    );
    finish(frame, done)
}

/// The staged row of code `KIND` over the places `D`, `A`, `B`.
#[inline(always)]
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
    } else {
        equality_dispatch::<KIND, D, A, B>(s)
    }
}

#[inline(always)]
fn equality_dispatch<const KIND: u8, const D: u8, const A: u8, const B: u8>(s: S) -> Out {
    if const { KIND == STAGED_LOOSE_EQ } {
        equality_row::<false, false>(Places::new::<D, A, B>(s))
    } else if const { KIND == STAGED_LOOSE_NE } {
        equality_row::<false, true>(Places::new::<D, A, B>(s))
    } else if const { KIND == STAGED_STRICT_EQ } {
        equality_row::<true, false>(Places::new::<D, A, B>(s))
    } else if const { KIND == STAGED_STRICT_NE } {
        equality_row::<true, true>(Places::new::<D, A, B>(s))
    } else if const { KIND == STAGED_VALUE_EQ } {
        value_equality_row::<false>(Places::new::<D, A, B>(s))
    } else if const { KIND == STAGED_VALUE_NE } {
        value_equality_row::<true>(Places::new::<D, A, B>(s))
    } else {
        exit_here(s)
    }
}
