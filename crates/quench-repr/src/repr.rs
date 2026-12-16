//! The representation lattice: what a slot, register or array part is proven to hold.
//!
//! `Never ⊑ {I32 ⊑ I64, F64, Bool, Nil, Str, Ref, Func} ⊑ Any`. A proven representation other
//! than `Any` means the word is stored raw (`word`); `Any` stores a boxed word. Joins only
//! climb, so a fact a block proved stays true until a write widens it, and the widening is the
//! one event that retires what rested on it (`deps`).

/// A representation fact.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Repr {
    /// No value reaches here (bottom).
    Never,
    /// A 32-bit integer, stored as `i64` raw.
    I32,
    /// A 64-bit integer, raw.
    I64,
    /// A double, raw bits.
    F64,
    /// A boolean, raw 0 or 1.
    Bool,
    /// The nil (Lua) / undefined absence value.
    Nil,
    /// A string reference.
    Str,
    /// A table or object reference.
    Ref,
    /// A function reference.
    Func,
    /// Anything: a boxed word (top).
    Any,
}

impl Repr {
    /// Least upper bound.
    #[must_use]
    pub const fn join(self, other: Self) -> Self {
        use Repr::*;
        match (self, other) {
            (Never, x) | (x, Never) => x,
            (I32, I64) | (I64, I32) => I64,
            (a, b) if a as u8 == b as u8 => a,
            _ => Any,
        }
    }

    /// Greatest lower bound.
    #[must_use]
    pub const fn meet(self, other: Self) -> Self {
        use Repr::*;
        match (self, other) {
            (Any, x) | (x, Any) => x,
            (I32, I64) | (I64, I32) => I32,
            (a, b) if a as u8 == b as u8 => a,
            _ => Never,
        }
    }

    /// Whether `self ⊑ other`.
    #[must_use]
    pub const fn le(self, other: Self) -> bool {
        self.join(other) as u8 == other as u8
    }

    /// Whether a word of this representation is stored raw (unboxed).
    #[must_use]
    pub const fn is_raw(self) -> bool {
        !matches!(self, Repr::Any | Repr::Never)
    }

    /// Whether the representation is a reference the collector traces.
    #[must_use]
    pub const fn is_reference(self) -> bool {
        matches!(self, Repr::Str | Repr::Ref | Repr::Func | Repr::Any)
    }
}

#[cfg(test)]
mod tests {
    use super::Repr::{self, *};

    const ALL: [Repr; 10] = [Never, I32, I64, F64, Bool, Nil, Str, Ref, Func, Any];

    #[test]
    fn lattice_laws() {
        for a in ALL {
            assert_eq!(a.join(a), a);
            assert_eq!(a.meet(a), a);
            assert_eq!(a.join(Never), a);
            assert_eq!(a.join(Any), Any);
            assert_eq!(a.meet(Any), a);
            for b in ALL {
                assert_eq!(a.join(b), b.join(a));
                assert_eq!(a.meet(b), b.meet(a));
                assert!(a.le(a.join(b)));
                assert!(a.meet(b).le(a));
                for c in ALL {
                    assert_eq!(a.join(b).join(c), a.join(b.join(c)));
                }
            }
        }
    }

    #[test]
    fn ints_widen() {
        assert_eq!(I32.join(I64), I64);
        assert_eq!(I64.join(F64), Any);
        assert!(I32.le(I64));
        assert!(!I64.le(I32));
    }
}
