//! The one lattice algebra every fact lattice implements. A fact is a value of a bounded lattice: `join` is the fact both
//! operands hold, widened (the least upper bound); `meet` is the fact both hold, narrowed (the greatest lower bound).
//! `TOP` is the fact nothing is known beyond, `BOTTOM` the fact of no value. Narrowing a fact is `meet`; the type-level
//! ordering of word facts (`Weaker`, defined by `quench_edge`) is the same order at the type level.
//!
//! Every impl is checked by `assert_laws`, which each impl's tests run over its samples.

use core::fmt::Debug;

pub use quench_edge::lattice::Lattice;
pub use quench_edge::Weaker;

/// Checks the laws of `Lattice` over `samples` and their `TOP` and `BOTTOM`: idempotence, commutativity, associativity,
/// absorption, the units of `join` and `meet`, and the bounds. Panics at the first law a pair or triple breaks.
pub fn assert_laws<L: Lattice + Debug>(samples: &[L]) {
    let all: Vec<L> = samples.iter().cloned().chain([L::TOP, L::BOTTOM]).collect();
    for a in &all {
        assert_unary_laws(a);
        for b in &all {
            assert_binary_laws(a, b);
            for c in &all {
                assert_associative(a, b, c);
            }
        }
    }
}

fn assert_unary_laws<L: Lattice + Debug>(a: &L) {
    let join = |x: &L, y: &L| x.clone().join(y.clone());
    let meet = |x: &L, y: &L| x.clone().meet(y.clone());
    assert_eq!(join(a, a), *a, "join is idempotent at {a:?}");
    assert_eq!(meet(a, a), *a, "meet is idempotent at {a:?}");
    assert_eq!(join(a, &L::BOTTOM), *a, "BOTTOM is the unit of join at {a:?}");
    assert_eq!(meet(a, &L::TOP), *a, "TOP is the unit of meet at {a:?}");
    assert_eq!(join(a, &L::TOP), L::TOP, "TOP absorbs join at {a:?}");
    assert_eq!(meet(a, &L::BOTTOM), L::BOTTOM, "BOTTOM absorbs meet at {a:?}");
}

fn assert_binary_laws<L: Lattice + Debug>(a: &L, b: &L) {
    let join = |x: &L, y: &L| x.clone().join(y.clone());
    let meet = |x: &L, y: &L| x.clone().meet(y.clone());
    assert_eq!(join(a, b), join(b, a), "join commutes at {a:?}, {b:?}");
    assert_eq!(meet(a, b), meet(b, a), "meet commutes at {a:?}, {b:?}");
    assert_eq!(join(a, &meet(a, b)), *a, "absorption of meet into join at {a:?}, {b:?}");
    assert_eq!(meet(a, &join(a, b)), *a, "absorption of join into meet at {a:?}, {b:?}");
    assert_eq!(a.clone().leq(b.clone()), join(a, b) == *b, "leq is the order of join at {a:?}, {b:?}");
}

fn assert_associative<L: Lattice + Debug>(a: &L, b: &L, c: &L) {
    let join = |x: &L, y: &L| x.clone().join(y.clone());
    let meet = |x: &L, y: &L| x.clone().meet(y.clone());
    assert_eq!(join(&join(a, b), c), join(a, &join(b, c)), "join associates at {a:?}, {b:?}, {c:?}");
    assert_eq!(meet(&meet(a, b), c), meet(a, &meet(b, c)), "meet associates at {a:?}, {b:?}, {c:?}");
}

#[cfg(test)]
mod tests {
    use super::assert_laws;
    use crate::call_facts::{ArgFact, ExactShape, NUMBER_LANGUAGE, OBJECT_LANGUAGE};
    use quench_edge::ShapeId;

    #[test]
    fn argument_facts_are_a_bounded_lattice() {
        let shape = ExactShape { shape: ShapeId::from_raw(7), link: Some(3), layout: None };
        let other_shape = ExactShape { shape: ShapeId::from_raw(8), ..shape };
        assert_laws(&[
            ArgFact::INT32,
            ArgFact::new(NUMBER_LANGUAGE, None),
            ArgFact::new(OBJECT_LANGUAGE | NUMBER_LANGUAGE, Some(shape)),
            ArgFact::new(OBJECT_LANGUAGE, Some(other_shape)),
            ArgFact::new(OBJECT_LANGUAGE, None),
            ArgFact::new(1 << 4, None),
        ]);
    }
}
