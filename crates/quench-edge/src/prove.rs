//! The provers: each checks a fact of its subject through `check`, which mints the proof only if the fact holds. `None`
//! means "not proven", and the caller takes its slow path (the interpreter), never a guess.

use crate::fact::{Function, Int32, Number, Object, Str};
use crate::proof::{Proven, check};
use crate::site::{Observed, SiteFact};
use crate::world::ClosedWorld;

#[inline(always)]
pub fn prove_int32(raw: u64) -> Option<Proven<Int32>> {
    check(Int32, raw)
}

#[inline(always)]
pub fn prove_number(raw: u64) -> Option<Proven<Number>> {
    check(Number, raw)
}

/// A direct string record. A rope or heap string is not proven here (its cell decides it).
#[inline(always)]
pub fn prove_string(raw: u64) -> Option<Proven<Str>> {
    check(Str, raw)
}

/// A direct object-family record other than a function (`Object` excludes callables).
#[inline(always)]
pub fn prove_object(raw: u64) -> Option<Proven<Object>> {
    check(Object, raw)
}

#[inline(always)]
pub fn prove_function(raw: u64) -> Option<Proven<Function>> {
    check(Function, raw)
}

/// What a site saw (`seen`) satisfies `fact`.
#[inline(always)]
pub fn prove_site(fact: SiteFact, seen: Observed) -> Option<Proven<SiteFact>> {
    check(fact, seen)
}

/// The program is closed: `open_because` is `None` (its dynamic code's reason is absent).
#[inline(always)]
pub fn prove_closed_world(open_because: Option<&'static str>) -> Option<Proven<ClosedWorld>> {
    check(ClosedWorld, open_because)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::encoding::ValueLayout;

    #[test]
    fn an_int32_word_is_proven_and_a_fraction_is_not() {
        let word = ValueLayout::INT_TAG;
        let proof = prove_int32(word).expect("an int32 word");
        assert_eq!(*proof.subject(), word);
        assert!(prove_int32(0.5f64.to_bits()).is_none());
    }

    #[test]
    fn a_closed_program_is_proven_only_without_a_reason_it_is_open() {
        assert!(prove_closed_world(None).is_some());
        assert!(prove_closed_world(Some("eval")).is_none());
    }
}
