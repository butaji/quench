//! Lifetime facts. The lattice value is the machine's own `Place`; `None` is "no value reaches
//! here". Register < Frame < Region < Heap is a chain (a shorter-lived value may always live
//! longer); `Static` (built before the program runs) is beside the chain, so joining it with
//! any other place gives `Heap`.

use quench_machine::Place;

use crate::Lattice;

/// A lifetime fact.
pub type Life = Option<Place>;

const fn rank(place: Place) -> u8 {
    match place {
        Place::Register => 1,
        Place::Frame => 2,
        Place::Region => 3,
        Place::Static => 4,
        Place::Heap => 5,
    }
}

impl Lattice for Life {
    fn bottom() -> Self {
        None
    }

    fn top() -> Self {
        Some(Place::Heap)
    }

    fn join(&self, other: &Self) -> Self {
        match (*self, *other) {
            (None, x) | (x, None) => x,
            (Some(a), Some(b)) if a == b => Some(a),
            (Some(Place::Static), _) | (_, Some(Place::Static)) => Some(Place::Heap),
            (Some(a), Some(b)) => Some(if rank(a) > rank(b) { a } else { b }),
        }
    }

    fn meet(&self, other: &Self) -> Self {
        match (*self, *other) {
            (None, _) | (_, None) => None,
            (Some(a), Some(b)) if a == b => Some(a),
            (Some(Place::Heap), x) | (x, Some(Place::Heap)) => x,
            (Some(Place::Static), _) | (_, Some(Place::Static)) => None,
            (Some(a), Some(b)) => Some(if rank(a) < rank(b) { a } else { b }),
        }
    }
}
