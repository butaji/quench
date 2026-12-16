//! (`Proofs::exit_of`, `Proofs::thrown_at`, `Proofs::caught_at`). A throw the image lowers passes the value's word and
//! its kind (`kind`) to the throw edge; a value no kind names is refused by the driver.
//!
//! A handler binds the set of kinds its throws carry: `Caught`, sealed here. It is built only from kinds (`Caught::of`,
//! `Caught::raised`) and joins, and a handler reads its binding through `Caught::binding`, so no caller can assemble a
//! set the joins did not produce.

use crate::thrown_kind;

/// The bit of the Number kind in a `Caught` set.
const NUMBER_BIT: u8 = 1;
/// The bit of the string kind in a `Caught` set.
const TEXT_BIT: u8 = 1 << 1;
/// The bit of the Error record kind in a `Caught` set.
const ERROR_RECORD_BIT: u8 = 1 << 2;
/// The bit of any other kind in a `Caught` set.
const OTHER_BIT: u8 = 1 << 3;
/// The bit of the nil kind in a `Caught` set.
const NIL_BIT: u8 = 1 << 4;
/// Every kind's bit: the set of a value whose kind is unknown.
const ALL_BITS: u8 = NUMBER_BIT | TEXT_BIT | ERROR_RECORD_BIT | OTHER_BIT | NIL_BIT;

/// The kind of a thrown value: a Number, a string, or an Error record the solve types (every site it may hold is an
/// Error class's), else `Other`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Thrown {
    /// A Number, which the solve types as a Number.
    Number,
    /// A string.
    Text,
    /// A record of an Error class, laid out as `error_class` names.
    ErrorRecord,
    /// Any other value, which no throw edge prints.
    Other,
    /// Nil, which an `error()` with no argument raises (`Raised::Nil`); the throw edge passes `thrown_kind::NIL`.
    Nil,
    /// A value that may be a Number and another kind, which no single kind names: a raise of it is refused where a
    /// throw edge passes its kind (`kind` is `None`).
    Mixed,
}

impl Thrown {
    /// The one row of each kind: the kind the throw edge is passed (`thrown_kind`), and the bits of the kinds
    /// this kind stands for (a `Mixed` value may be any of them).
    const fn row(self) -> (Option<i32>, u8) {
        match self {
            Self::Number => (Some(thrown_kind::NUMBER), NUMBER_BIT),
            Self::Text => (Some(thrown_kind::TEXT), TEXT_BIT),
            Self::ErrorRecord => (Some(thrown_kind::ERROR_RECORD), ERROR_RECORD_BIT),
            Self::Other => (None, OTHER_BIT),
            Self::Nil => (Some(thrown_kind::NIL), NIL_BIT),
            Self::Mixed => (None, ALL_BITS),
        }
    }

    /// The kind the throw edge is passed (`thrown_kind`); `None` for a value no edge prints.
    pub const fn kind(self) -> Option<i32> {
        self.row().0
    }

    const fn bits(self) -> u8 {
        self.row().1
    }
}

/// The kinds a handler binds, as a set: one bit per `Thrown` kind. Sealed: the constructors are `of`, `raised`, `join`
/// and the constants, so a set is the join of the kinds its throws carry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Caught {
    bits: u8,
}

/// How a handler binds a set of kinds (`Caught::binding`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Binding {
    /// No Number reaches the handler: the thrown word is bound as it is.
    Word,
    /// Only Numbers reach the handler: the word is the Number's binary64 bits.
    Number,
    /// A Number and another kind reach the handler: the payload's kind arrives with the word, at run time.
    Mixed,
}

impl Caught {
    /// No kind: no throw reaches the handler.
    pub const NONE: Self = Self { bits: 0 };
    /// Every kind: a throw of a value whose kind is unknown.
    pub const ALL: Self = Self { bits: ALL_BITS };

    /// The set of the one kind `kind`.
    pub const fn of(kind: Thrown) -> Self {
        Self { bits: kind.bits() }
    }

    /// The kinds of both `self` and `other`.
    pub const fn join(self, other: Self) -> Self {
        Self { bits: self.bits | other.bits }
    }

    /// Whether no kind is in the set.
    pub const fn is_empty(self) -> bool {
        self.bits == 0
    }

    /// Whether `kind` (not `Thrown::Mixed`) is in the set.
    pub const fn contains(self, kind: Thrown) -> bool {
        self.bits & kind.bits() != 0
    }

    /// How a handler binds the set: a Number alone as its bits, a Number with another kind as `Mixed`, and any set
    /// without a Number as the word.
    pub const fn binding(self) -> Binding {
        if !self.contains(Thrown::Number) {
            Binding::Word
        } else if self.bits & !NUMBER_BIT == 0 {
            Binding::Number
        } else {
            Binding::Mixed
        }
    }
}
