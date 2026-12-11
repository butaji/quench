//! The builtins of strings, arrays and Numbers a body calls by identity (`native_calls`),
//! run inline on their staged rows (`staged::builtins`, `staged::strings`): the interpreter
//! runs the same rows on `Concrete`, so a case a row leaves at its miss is the case the
//! interpreter's own step takes, and the call leaves at its PC to run it. Each row reads what
//! it proves once: a string record's form in place, an array's backing through its record.

#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::tier_surface::Native;

/// A builtin a call runs on its staged row.
#[derive(Clone, Copy)]
pub(crate) enum Builtin {
    /// `String.prototype.charCodeAt` of a flat string at an int32 index.
    CharCodeAt,
    /// `String.prototype.charAt` of a flat string at an int32 index of an ASCII unit.
    CharAt,
    /// `Array.prototype.push` of one Number, boolean or other value that is no reference.
    Push,
    /// `Array.prototype.pop`.
    Pop,
    /// `Number.isInteger` of a Number.
    IsInteger,
    /// `Array.prototype.includes` of one int32 over a dense array (`element_search`).
    Includes,
    /// `Array.prototype.indexOf` of one int32 over a dense array (`element_search`).
    IndexOf,
    /// `Array.isArray` of one value (`plain_array_argument`).
    IsArray,
    /// `Array.prototype.at` of one int32 over a dense array: its present element (`dense_element`).
    At,
}

impl Builtin {
    /// The builtin `native` is, if it is one a call runs inline.
    pub(crate) fn of(native: Native) -> Option<Self> {
        Some(match native {
            Native::StringCharCodeAt => Self::CharCodeAt,
            Native::StringCharAt => Self::CharAt,
            Native::ArrayPush => Self::Push,
            Native::ArrayPop => Self::Pop,
            Native::NumberIsInteger => Self::IsInteger,
            Native::ArrayIncludes => Self::Includes,
            Native::ArrayIndexOf => Self::IndexOf,
            Native::ArrayIsArray => Self::IsArray,
            Native::ArrayAt => Self::At,
            _ => return None,
        })
    }

    /// The arguments the builtin reads; a call passing another count takes the native.
    pub(crate) const fn arguments(self) -> u16 {
        match self {
            Self::Pop => 0,
            Self::CharCodeAt
            | Self::CharAt
            | Self::Push
            | Self::IsInteger
            | Self::Includes
            | Self::IndexOf
            | Self::IsArray
            | Self::At => 1,
        }
    }
}
