//! The stencil frame's miss edge (`EdgeEvent::Miss`): an operand place proved in the representation a
//! row asks for. A pinned register or an immediate is its own proof (`by_fact`); a tagged frame slot
//! is tested here, where its word is first consumed, and the row takes the `Int32` or `Float64`.

use crate::codes::*;
use crate::places::{read_place, rep_of, stage, widen};
use crate::staged::{EdgeEvent, FactEdge, Float64, Int32, IntFact, NumberFact};
use crate::typed_ir::Rep;
use crate::words::*;

/// The int32 an operand holds, proved here: an int place by its representation, a tagged word by
/// the int32 guard (or the pair guard the row already ran, `ints`), a double exactly an int32.
#[inline]
pub(crate) fn int_place<const P: u8, const H: u8>(
    s: &S,
    ints: Option<(Int32<u64>, Int32<u64>)>,
) -> Option<Int32<u64>> {
    let edge = FactEdge::at(EdgeEvent::Miss);
    let word = read_place::<P, H>(s);
    match rep_of(P) {
        Rep::Optional | Rep::MaybeNumber | Rep::Word | Rep::Byte | Rep::Static => unreachable!("a b-jit place holds no closed-only representation"),
        Rep::Int32 | Rep::Int64 => {
            Some(Int32::by_fact(word, IntFact::int32_home()))
        }
        Rep::Tagged => match ints {
            Some((left, right)) if H == HOLE_A || H == HOLE_B => {
                Some(if H == HOLE_A { left } else { right })
            }
            _ => Int32::guard(&mut stage(), word, (), &edge),
        },
        Rep::Float64 => Int32::exact_by(
            Float64::by_fact(word, NumberFact::float64_home()),
            truncate32,
            &edge,
        ),
    }
}

/// The binary64 bits of an operand, proved a Number. A constant place holds a Number the int32
/// immediate cannot (`base_region/plan.rs` sends an int word to `IMM`): its word is the bits.
#[inline]
pub(crate) fn number_place<const P: u8, const H: u8>(s: &S) -> Option<Float64<u64>> {
    let word = read_place::<P, H>(s);
    match rep_of(P) {
        _ if P == CONST => Some(Float64::by_fact(word, NumberFact::float64_home())),
        Rep::Float64 => Some(Float64::by_fact(word, NumberFact::float64_home())),
        Rep::Optional | Rep::MaybeNumber | Rep::Word | Rep::Byte | Rep::Static => unreachable!("a b-jit place holds no closed-only representation"),
        Rep::Int32 | Rep::Int64 => Some(Float64::of_int(
            &mut stage(),
            Int32::by_fact(word, IntFact::int32_home()),
        )),
        Rep::Tagged => {
            Float64::guard(&mut stage(), word, (), &FactEdge::at(EdgeEvent::Miss))
        }
    }
}

/// The int32 a bitwise operand speculates: an int word, or (where `numbers`) a double whose
/// truncation fits an int32, which is its ToInt32.
#[inline(always)]
pub(crate) fn bitwise_place<const P: u8, const H: u8>(s: &S, numbers: bool) -> Option<Int32<u64>> {
    let edge = FactEdge::at(EdgeEvent::Miss);
    let word = read_place::<P, H>(s);
    match rep_of(P) {
        Rep::Optional | Rep::MaybeNumber | Rep::Word | Rep::Byte | Rep::Static => unreachable!("a b-jit place holds no closed-only representation"),
        Rep::Int32 | Rep::Int64 => {
            Some(Int32::by_fact(word, IntFact::int32_home()))
        }
        Rep::Float64 => {
            Int32::exact_truncation(Float64::by_fact(word, NumberFact::float64_home()), &edge)
        }
        // A `match`, not `or_else`: a closure can't be marked always-inline, and a call is no stencil's.
        Rep::Tagged => match Int32::guard(&mut stage(), word, (), &edge) {
            Some(int) => Some(int),
            None if numbers => match Float64::guard(&mut stage(), word, (), &edge) {
                Some(number) => Int32::exact_truncation(number, &edge),
                None => None,
            },
            None => None,
        },
    }
}

/// The int32 an array index operand holds: an int32, or a double equal to one.
#[inline(always)]
pub(crate) fn index_of<const P: u8, const H: u8>(s: &S) -> Option<i32> {
    if rep_of(P) != Rep::Float64 {
        return int_place::<P, H>(s, None).map(|int| int.word() as u32 as i32);
    }
    let f = f64::from_bits(read_place::<P, H>(s));
    let narrow = truncate32(f);
    (f64::from_bits(widen(narrow as u32 as u64)) == f).then_some(narrow)
}
