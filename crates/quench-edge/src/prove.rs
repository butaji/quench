//! The provers of non-word facts: each checks a fact of its subject through `check`, which mints the proof only if the
//! fact holds. `None` means "not proven", and the caller takes its slow path (the interpreter), never a guess. Word
//! facts are proved by `Value::prove`, which yields the one representation of a word with its fact.

use crate::proof::{Proven, check};
use crate::site::{Observed, SiteFact};
use crate::world::ClosedWorld;

/// What a site saw (`seen`) satisfies `fact`.
#[must_use]
#[inline(always)]
pub fn prove_site(fact: SiteFact, seen: Observed) -> Option<Proven<SiteFact>> {
    check(fact, seen)
}

/// The program is closed: `open_because` is `None` (its dynamic code's reason is absent).
#[must_use]
#[inline(always)]
pub fn prove_closed_world(open_because: Option<&'static str>) -> Option<Proven<ClosedWorld>> {
    check(ClosedWorld, open_because)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::encoding::ValueLayout;
    use crate::fact::Int32;
    use crate::value::Value;

    #[test]
    fn an_int32_word_is_proven_and_a_fraction_is_not() {
        let word = ValueLayout::INT_TAG;
        let proof = Value::<Int32>::prove(Value::from_raw(word)).expect("an int32 word");
        assert_eq!(proof.word(), word);
        assert!(Value::<Int32>::prove(Value::from_raw(0.5f64.to_bits())).is_none());
    }

    #[test]
    fn a_closed_program_is_proven_only_without_a_reason_it_is_open() {
        assert!(prove_closed_world(None).is_some());
        assert!(prove_closed_world(Some("eval")).is_none());
    }
}
