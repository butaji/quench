//! The `typeof` name a value's language set or kind decides, as its index in `bytecode::TYPEOF_NAMES`.
use super::language;
use super::{TYPEOF_NUMBER, TYPEOF_OBJECT, typeof_name_index};

/// The index in `bytecode::TYPEOF_NAMES` of the one name `typeof` yields for every value of the language
/// set `languages` (the `language` bits), where the set decides one: a set of functions is `function`, a
/// set of Numbers is `number`, and a set of direct objects and arrays (or none) is `object`. A set that
/// may name either (a generic object, or a mix of kinds) has none, so a fold built on it leaves at its test.
pub const fn language_typeof_index(languages: u16) -> Option<u64> {
    if languages == language::FUNCTION {
        Some(typeof_name_index("function"))
    } else if languages == language::NUMBER {
        Some(TYPEOF_NUMBER)
    } else if languages & !(language::OBJECT_PLAIN | language::ARRAY) == 0 {
        Some(TYPEOF_OBJECT)
    } else {
        None
    }
}

/// The kind a heap value's `typeof` name follows from its cell (a string, a BigInt, a symbol, an
/// object or a function), as its index in `bytecode::TYPEOF_NAMES`: what `Frame::type_of` proves.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TypeofKind(u64);

impl TypeofKind {
    /// The kind whose `typeof` name is `bytecode::TYPEOF_NAMES[index]`.
    #[inline]
    pub const fn of_index(index: u64) -> Self {
        Self(index)
    }

    /// The index in `bytecode::TYPEOF_NAMES` of this kind's name.
    #[inline]
    pub(crate) const fn index(self) -> u64 {
        self.0
    }
}

#[cfg(not(stencil_build))]
/// The interpreter's `immediate_typeof_index` of `value`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn concrete_immediate_typeof_index(value: crate::Value) -> Option<usize> {
    let mut stage = crate::staged::Concrete::new();
    super::immediate_typeof_index(&mut stage, value.to_bits(), ()).map(|index| index as usize)
}
