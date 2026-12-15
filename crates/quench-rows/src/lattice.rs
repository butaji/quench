//! The one lattice algebra every fact lattice implements. A fact is a value of a bounded lattice: `join` is the fact both
//! operands hold, widened (the least upper bound); `meet` is the fact both hold, narrowed (the greatest lower bound).
//! `TOP` is the fact nothing is known beyond, `BOTTOM` the fact of no value. Narrowing a fact is `meet`; the type-level
//! ordering of word facts (`Weaker`, defined by `quench_edge`) is the same order at the type level.
//!
//! Every impl is checked by `assert_laws`, which each impl's tests run over its samples.

use core::fmt::Debug;

pub use quench_edge::Weaker;

/// A bounded lattice. `leq` is the order: `a` is at most `b` where `b` already holds everything `a` does.
pub trait Lattice: Copy + Eq {
    /// The top: the fact nothing is known beyond. The unit of `meet`, absorbing for `join`.
    const TOP: Self;
    /// The bottom: the fact of no value. The unit of `join`, absorbing for `meet`.
    const BOTTOM: Self;

    /// The least upper bound: the fact both `self` and `other` hold, widened.
    fn join(self, other: Self) -> Self;

    /// The greatest lower bound: the fact both `self` and `other` hold, narrowed.
    fn meet(self, other: Self) -> Self;

    /// Whether `self` is at most `other`: joining it into `other` changes nothing.
    fn leq(self, other: Self) -> bool {
        self.join(other) == other
    }
}

/// Checks the laws of `Lattice` over `samples` and their `TOP` and `BOTTOM`: idempotence, commutativity, associativity,
/// absorption, the units of `join` and `meet`, and the bounds. Panics at the first law a pair or triple breaks.
pub fn assert_laws<L: Lattice + Debug>(samples: &[L]) {
    let all: Vec<L> = samples.iter().copied().chain([L::TOP, L::BOTTOM]).collect();
    for &a in &all {
        assert_unary_laws(a);
        for &b in &all {
            assert_binary_laws(a, b);
            for &c in &all {
                assert_associative(a, b, c);
            }
        }
    }
}

fn assert_unary_laws<L: Lattice + Debug>(a: L) {
    assert_eq!(a.join(a), a, "join is idempotent at {a:?}");
    assert_eq!(a.meet(a), a, "meet is idempotent at {a:?}");
    assert_eq!(a.join(L::BOTTOM), a, "BOTTOM is the unit of join at {a:?}");
    assert_eq!(a.meet(L::TOP), a, "TOP is the unit of meet at {a:?}");
    assert_eq!(a.join(L::TOP), L::TOP, "TOP absorbs join at {a:?}");
    assert_eq!(a.meet(L::BOTTOM), L::BOTTOM, "BOTTOM absorbs meet at {a:?}");
}

fn assert_binary_laws<L: Lattice + Debug>(a: L, b: L) {
    assert_eq!(a.join(b), b.join(a), "join commutes at {a:?}, {b:?}");
    assert_eq!(a.meet(b), b.meet(a), "meet commutes at {a:?}, {b:?}");
    assert_eq!(a.join(a.meet(b)), a, "absorption of meet into join at {a:?}, {b:?}");
    assert_eq!(a.meet(a.join(b)), a, "absorption of join into meet at {a:?}, {b:?}");
    assert_eq!(a.leq(b), a.join(b) == b, "leq is the order of join at {a:?}, {b:?}");
}

fn assert_associative<L: Lattice + Debug>(a: L, b: L, c: L) {
    assert_eq!(a.join(b).join(c), a.join(b.join(c)), "join associates at {a:?}, {b:?}, {c:?}");
    assert_eq!(a.meet(b).meet(c), a.meet(b.meet(c)), "meet associates at {a:?}, {b:?}, {c:?}");
}
