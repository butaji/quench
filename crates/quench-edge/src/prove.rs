//! The minters: each proves a raw word's value fact through the edge's mint, which runs the fact's predicate and
//! mints the proof only if it holds. `None` means "not proven", and the caller takes its slow path (the
//! interpreter), never a guess.

use quench_rows::binding::{EdgeMint, Proven};

use crate::fact::{Function, Int32, Number, Object, Str};
use crate::Edge;

#[inline(always)]
pub fn prove_int32(raw: u64) -> Option<Proven<Int32>> {
    Edge.prove(Int32, raw)
}

#[inline(always)]
pub fn prove_number(raw: u64) -> Option<Proven<Number>> {
    Edge.prove(Number, raw)
}

/// A direct string record. A rope or heap string is not proven here (its cell decides it).
#[inline(always)]
pub fn prove_string(raw: u64) -> Option<Proven<Str>> {
    Edge.prove(Str, raw)
}

/// A direct object-family record other than a function (`Object` excludes callables).
#[inline(always)]
pub fn prove_object(raw: u64) -> Option<Proven<Object>> {
    Edge.prove(Object, raw)
}

#[inline(always)]
pub fn prove_function(raw: u64) -> Option<Proven<Function>> {
    Edge.prove(Function, raw)
}

#[cfg(test)]
mod tests {
    use quench_rows::binding::{Dep, Dyn, Generation, Space};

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
    fn promotion_stables_only_the_word_the_edge_proved() {
        let dep = Dep::owner(Space(9), 7);
        let word = ValueLayout::INT_TAG;
        let (stable, _) = Edge.promote(Int32, Dyn::new(word), dep, Generation::INITIAL).expect("an int32 word");
        assert_eq!(*stable.get(), word);
        assert!(Edge.promote(Int32, Dyn::new(0.5f64.to_bits()), dep, Generation::INITIAL).is_err());
    }
}
