//! Type facts: which kinds of value can reach a point, the range of its integers, and the exact
//! shape of its objects. TypeScript types and edge checks both land here.

use crate::{Exact, Lattice};

/// The value kinds of the shared core calculus; front ends map their values onto these.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Kind {
    Nil,
    Bool,
    Int,
    Float,
    Str,
    Sym,
    BigInt,
    Object,
    Function,
}

/// A set of kinds (a bitset: join is union).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Kinds(u16);

impl Kinds {
    pub const NONE: Self = Self(0);
    pub const ALL: Self = Self((1 << (Kind::Function as u16 + 1)) - 1);

    pub const fn of(kind: Kind) -> Self {
        Self(1 << kind as u16)
    }

    pub const fn with(self, kind: Kind) -> Self {
        Self(self.0 | Self::of(kind).0)
    }

    pub const fn contains(self, kind: Kind) -> bool {
        self.0 & Self::of(kind).0 != 0
    }

    /// The one kind this set holds, if it holds exactly one.
    pub fn single(self) -> Option<Kind> {
        const KINDS: [Kind; 9] = [
            Kind::Nil,
            Kind::Bool,
            Kind::Int,
            Kind::Float,
            Kind::Str,
            Kind::Sym,
            Kind::BigInt,
            Kind::Object,
            Kind::Function,
        ];
        (self.0.count_ones() == 1).then(|| KINDS[self.0.trailing_zeros() as usize])
    }
}

impl Lattice for Kinds {
    fn bottom() -> Self {
        Self::NONE
    }

    fn top() -> Self {
        Self::ALL
    }

    fn join(&self, other: &Self) -> Self {
        Self(self.0 | other.0)
    }

    fn meet(&self, other: &Self) -> Self {
        Self(self.0 & other.0)
    }
}

/// The integers an `Int` may hold, inclusive. Empty when `lo > hi`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Interval {
    pub lo: i64,
    pub hi: i64,
}

impl Interval {
    pub const EMPTY: Self = Self { lo: 1, hi: 0 };
    pub const I32: Self = Self {
        lo: i32::MIN as i64,
        hi: i32::MAX as i64,
    };

    pub const fn point(value: i64) -> Self {
        Self {
            lo: value,
            hi: value,
        }
    }

    pub const fn is_empty(self) -> bool {
        self.lo > self.hi
    }

    pub const fn within(self, other: Self) -> bool {
        self.is_empty() || (other.lo <= self.lo && self.hi <= other.hi)
    }
}

impl Lattice for Interval {
    fn bottom() -> Self {
        Self::EMPTY
    }

    fn top() -> Self {
        Self {
            lo: i64::MIN,
            hi: i64::MAX,
        }
    }

    fn join(&self, other: &Self) -> Self {
        match (self.is_empty(), other.is_empty()) {
            (true, _) => *other,
            (_, true) => *self,
            _ => Self {
                lo: self.lo.min(other.lo),
                hi: self.hi.max(other.hi),
            },
        }
    }

    fn meet(&self, other: &Self) -> Self {
        let met = Self {
            lo: self.lo.max(other.lo),
            hi: self.hi.min(other.hi),
        };
        if met.is_empty() { Self::EMPTY } else { met }
    }
}

/// A hidden-class (shape) identity: the digest of its construction (site and transitions), so
/// the same shape has the same id in every run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ShapeId(pub u64);

/// What kind of value reaches a point: its kinds, its integer range (meaningful when `Int` is
/// among the kinds) and its object shape (meaningful when `Object` is).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Ty {
    pub kinds: Kinds,
    pub int: Interval,
    pub shape: Exact<ShapeId>,
}

impl Ty {
    pub const fn kind(kind: Kind) -> Self {
        Self {
            kinds: Kinds::of(kind),
            int: Interval::EMPTY,
            shape: Exact::None,
        }
    }

    pub const fn int(range: Interval) -> Self {
        Self {
            int: range,
            ..Self::kind(Kind::Int)
        }
    }

    pub const fn object(shape: ShapeId) -> Self {
        Self {
            shape: Exact::Is(shape),
            ..Self::kind(Kind::Object)
        }
    }
}

impl Lattice for Ty {
    fn bottom() -> Self {
        Self {
            kinds: Kinds::NONE,
            int: Interval::EMPTY,
            shape: Exact::None,
        }
    }

    fn top() -> Self {
        Self {
            kinds: Kinds::ALL,
            int: Interval::top(),
            shape: Exact::Any,
        }
    }

    fn join(&self, other: &Self) -> Self {
        Self {
            kinds: self.kinds.join(&other.kinds),
            int: self.int.join(&other.int),
            shape: self.shape.join(&other.shape),
        }
    }

    fn meet(&self, other: &Self) -> Self {
        Self {
            kinds: self.kinds.meet(&other.kinds),
            int: self.int.meet(&other.int),
            shape: self.shape.meet(&other.shape),
        }
    }
}
