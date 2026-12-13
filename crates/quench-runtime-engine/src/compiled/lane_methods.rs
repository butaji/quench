//! Lane methods the compiled tiers call that use only the runtime's types and the compiled tiers' own plain data, so they
//! sit below the lane: the lane re-exports each trait at its old path, and the compiled tiers name it here
//! (`compiled_ext_traits`).
use quench_runtime::Value;
use quench_runtime::staged::call_leaf::{CAPTURE_LEAF, CONTEXT_LEAF, NOT_LEAF, PLAIN_LEAF, THIS_LEAF};
use quench_runtime::vm::engine_types::{Admission, CallEntry, LeafForm, OperandKinds, ScriptGeneration};

use crate::compiled::lane_types::OperandClass;

#[quench_macros::ext(AdmissionOps1)]
impl Admission {
    #[inline(always)]
    const fn generation(self) -> ScriptGeneration {
        self.0 as u32
    }

    /// The generation's bits and the lane's condition bits: what a link proved for any program.
    const RUN: u64 = ScriptGeneration::MAX as u64 | Self::CONDITIONS;

    /// Whether a link made under `self` for another program admits a call in the lane whose
    /// admission is `lane`: the generation and conditions in one compare (a link carries no
    /// condition bit, so a run that calls no script functions or has a construction pending
    /// refuses it, as it refuses its own program's links), and a program other than the lane's.
    #[inline(always)]
    fn admits_across(self, lane: Admission) -> bool {
        (self.0 ^ lane.0) & Self::RUN == 0 && self.program() != lane.program()
    }

    /// Whether `self` was made in the lane's current generation and program, whatever the lane's
    /// conditions and diagnostics: what a plan built now may rely on (`direct_callee_in_lane`).
    /// Diagnostics only observe; `UNPROVEN` only gates the plain call, never a direct one (via the cell).
    #[inline(always)]
    fn current(self, lane: Admission) -> bool {
        (self.0 ^ lane.0) & !(Self::CONDITIONS | Self::DIAGNOSED | Self::UNPROVEN) == 0
    }

    /// Whether `self` was made in the lane's current generation, whatever its program.
    #[inline(always)]
    fn of_generation(self, lane: Admission) -> bool {
        self.generation() == lane.generation()
    }

    /// Whether an entry made under `self` admits a call under the lane's `lane`, proved or
    /// not: every unproved path's test (`Vm::script_call_holds`, the relinks). The proved
    /// call compares the words whole.
    #[inline(always)]
    const fn admits(self, lane: Admission) -> bool {
        self.0 & !Self::UNPROVEN == lane.0
    }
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

#[quench_macros::ext(CallEntryOps1)]
impl CallEntry {
    /// Whether a call that does not answer it otherwise activates the target as its registers
    /// alone (`activate_in_lane`): a leaf's every call but the plain one does.
    #[inline(always)]
    pub(crate) fn activates(self) -> bool {
        matches!(
            self,
            Self::Activates | Self::Leaf | Self::CaptureLeaf | Self::ContextLeaf | Self::ThisLeaf
        )
    }

    /// The leaf entry of a body whose records read the context as `form` says.
    #[inline]
    pub(crate) fn leaf(form: LeafForm) -> Self {
        match form {
            CONTEXT_LEAF => Self::ContextLeaf,
            CAPTURE_LEAF => Self::CaptureLeaf,
            THIS_LEAF => Self::ThisLeaf,
            _ => Self::Leaf,
        }
    }

    /// The form of a leaf entry, `NOT_LEAF` for any other.
    #[inline(always)]
    pub(crate) fn leaf_form(self) -> LeafForm {
        match self {
            Self::Leaf => PLAIN_LEAF,
            Self::CaptureLeaf => CAPTURE_LEAF,
            Self::ContextLeaf => CONTEXT_LEAF,
            Self::ThisLeaf => THIS_LEAF,
            _ => NOT_LEAF,
        }
    }
}
