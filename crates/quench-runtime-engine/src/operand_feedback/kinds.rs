//! operand_feedback: the operand-kind lattice a site's byte holds, and the kind of one operand.
use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;

/// The kinds of a site's operands ordered by how much a specialization must allow: a site never
/// declined (`Unseen`), only int32s, Numbers whose int32 step failed, anything else.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum OperandClass {
    Unseen,
    Int32,
    Number,
    Any,
}

#[quench_macros::ext(OperandKindsOps1)]
impl OperandKinds {
    /// A site that never declined its int32 handler.
    pub(crate) const NONE: Self = Self(0);
    /// An int32 operand met in an execution that declined.
    pub(crate) const INT32: Self = Self(1 << 0);
    /// A Number that is no int32.
    pub(crate) const DOUBLE: Self = Self(1 << 1);
    /// A string operand.
    pub(crate) const STRING: Self = Self(1 << 2);
    /// A BigInt operand.
    pub(crate) const BIGINT: Self = Self(1 << 3);
    /// Any other operand: undefined, null, a boolean, an object, a symbol.
    pub(crate) const OTHER: Self = Self(1 << 4);
    /// Two int32 operands whose int32 step declined: the result left the int32 range.
    pub(crate) const WIDENED: Self = Self(1 << 5);
    const ELEMENTS: Self = Self(Self::DENSE.0 | Self::TYPED.0);
    /// The kinds past Numbers.
    const BEYOND_NUMBER: Self = Self(Self::STRING.0 | Self::BIGINT.0 | Self::OTHER.0);
    /// The kinds that make a Number site's int32 step fail.
    const WIDER_NUMBER: Self = Self(Self::DOUBLE.0 | Self::WIDENED.0);

    #[inline]
    pub(crate) const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    #[inline(always)]
    pub(crate) const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    #[inline(always)]
    pub(super) const fn intersects(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }

    /// Where the site lies in the lattice `Unseen < Int32 < Number < Any`.
    pub(crate) const fn class(self) -> OperandClass {
        if self.intersects(Self::BEYOND_NUMBER) {
            OperandClass::Any
        } else if self.intersects(Self::WIDER_NUMBER) {
            OperandClass::Number
        } else if self.contains(Self::INT32) {
            OperandClass::Int32
        } else {
            OperandClass::Unseen
        }
    }

    pub(crate) const fn has_string(self) -> bool {
        self.contains(Self::STRING)
    }

    /// Whether no operand pair can change what a reader decides from the byte, its class (`Any`
    /// already) and whether it met a string (`has_string`): a note past this classifies nothing.
    #[inline(always)]
    pub(super) const fn settled(self) -> bool {
        self.intersects(Self::BEYOND_NUMBER) && self.has_string()
    }

    /// Whether an element site met a dense or typed element.
    pub(crate) const fn element_admitted(self) -> bool {
        self.intersects(Self::ELEMENTS)
    }

    /// The kind of one operand: int32 and double by their tags, a string or record by its handle's
    /// family, the rest out of line.
    #[inline(always)]
    pub(super) fn of(heap: quench_runtime::vm::tier_queries::HeapReads<'_>, value: Value) -> Self {
        match Self::of_word(value) {
            Some(kind) => kind,
            None if value.direct_string_index().is_some() => Self::STRING,
            None => Self::of_cell(heap, value),
        }
    }

    /// The kind of one operand its word decides: int32 and double by their tags, an object or array
    /// record by its handle's family, and `null`, `undefined` or a Boolean outside the heap. `None`
    /// for a string or a cell, which `of` reads.
    #[inline(always)]
    pub(super) fn of_word(value: Value) -> Option<Self> {
        if value.as_int().is_some() {
            Some(Self::INT32)
        } else if value.is_double() {
            Some(Self::DOUBLE)
        } else if value.is_record() || !value.is_heap() {
            Some(Self::OTHER)
        } else {
            None
        }
    }

    /// The kind of a value whose family does not decide it: a legacy cell, a BigInt or other.
    #[cold]
    #[inline(never)]
    fn of_cell(heap: quench_runtime::vm::tier_queries::HeapReads<'_>, value: Value) -> Self {
        if matches!(
            heap.get(value),
            Some(quench_runtime::tier_surface::Cell::BigInt(_))
        ) {
            Self::BIGINT
        } else {
            Self::OTHER
        }
    }

    /// The kinds of an execution's two operands; two int32s that reach here widened.
    #[inline(always)]
    pub(super) fn of_pair(
        heap: quench_runtime::vm::tier_queries::HeapReads<'_>,
        left: Value,
        right: Value,
    ) -> Self {
        let kinds = Self::of(heap, left).union(Self::of(heap, right));
        if kinds == Self::INT32 {
            kinds.union(Self::WIDENED)
        } else {
            kinds
        }
    }
}
