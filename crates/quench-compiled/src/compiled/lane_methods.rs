//! Lane methods the compiled tiers call that use only the runtime's types and the compiled tiers' own plain data, so they
//! sit below the lane: the lane re-exports each trait at its old path, and the compiled tiers name it here
//! (`compiled_ext_traits`).
use quench_rows::Lattice;
use quench_runtime::Value;
use quench_runtime::staged::call_leaf::{CAPTURE_LEAF, CONTEXT_LEAF, NOT_LEAF, PLAIN_LEAF, THIS_LEAF};
use quench_runtime::vm::Vm;
use quench_runtime::vm::engine_types::{Admission, CallEntry, LeafForm, OperandKinds, ScriptCallTarget, ScriptGeneration};

use crate::compiled::lane_types::OperandClass;

#[quench_macros::ext(AdmissionOps1)]
impl Admission {
    #[inline]
    const fn generation(self) -> ScriptGeneration {
        self.0 as u32
    }

    /// The generation's bits and the lane's condition bits: what a link proved for any program.
    const RUN: u64 = ScriptGeneration::MAX as u64 | Self::CONDITIONS;

    /// Whether a link made under `self` for another program admits a call in the lane whose
    /// admission is `lane`: the generation and conditions in one compare (a link carries no
    /// condition bit, so a run that calls no script functions or has a construction pending
    /// refuses it, as it refuses its own program's links), and a program other than the lane's.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn admits_across(self, lane: Admission) -> bool {
        (self.0 ^ lane.0) & Self::RUN == 0 && self.program() != lane.program()
    }

    /// Whether `self` was made in the lane's current generation and program, whatever the lane's
    /// conditions and diagnostics: what a plan built now may rely on (`direct_callee_in_lane`).
    /// Diagnostics only observe; `UNPROVEN` only gates the plain call, never a direct one (via the cell).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn current(self, lane: Admission) -> bool {
        (self.0 ^ lane.0) & !(Self::CONDITIONS | Self::DIAGNOSED | Self::UNPROVEN) == 0
    }

    /// Whether `self` was made in the lane's current generation, whatever its program.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn of_generation(self, lane: Admission) -> bool {
        self.generation() == lane.generation()
    }

    /// Whether an entry made under `self` admits a call under the lane's `lane`, proved or
    /// not: every unproved path's test (`Vm::script_call_admits`, the relinks). The proved
    /// call compares the words whole.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    const fn admits(self, lane: Admission) -> bool {
        self.0 & !Self::UNPROVEN == lane.0
    }
}

#[quench_macros::ext(OperandKindsOps1)]
impl OperandKinds {
    /// An int32 operand met in an execution that declined.
    pub const INT32: Self = Self(1 << 0);
    /// A Number that is no int32.
    pub const DOUBLE: Self = Self(1 << 1);
    /// A string operand.
    pub const STRING: Self = Self(1 << 2);
    /// A BigInt operand.
    pub const BIGINT: Self = Self(1 << 3);
    /// Any other operand: undefined, null, a boolean, an object, a symbol.
    pub const OTHER: Self = Self(1 << 4);
    /// Two int32 operands whose int32 step declined: the result left the int32 range.
    pub const WIDENED: Self = Self(1 << 5);
    const ELEMENTS: Self = Self(Self::DENSE.0 | Self::TYPED.0);
    /// The kinds past Numbers.
    const BEYOND_NUMBER: Self = Self(Self::STRING.0 | Self::BIGINT.0 | Self::OTHER.0);
    /// The kinds that make a Number site's int32 step fail.
    const WIDER_NUMBER: Self = Self(Self::DOUBLE.0 | Self::WIDENED.0);

    #[inline]
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    #[inline]
    pub(super) const fn intersects(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }

    /// Where the site lies in the lattice `Unseen < Int32 < Number < Any`.
    pub const fn class(self) -> OperandClass {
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

    pub const fn has_string(self) -> bool {
        self.contains(Self::STRING)
    }

    /// Whether no operand pair can change what a reader decides from the byte, its class (`Any`
    /// already) and whether it met a string (`has_string`): a note past this classifies nothing.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) const fn settled(self) -> bool {
        self.intersects(Self::BEYOND_NUMBER) && self.has_string()
    }

    /// Whether an element site met a dense or typed element.
    pub const fn element_admitted(self) -> bool {
        self.intersects(Self::ELEMENTS)
    }

    /// The kind of one operand: int32 and double by their tags, a string or record by its handle's
    /// family, the rest out of line.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn of(heap: quench_runtime::vm::tier_queries::HeapReads<'_>, value: Value) -> Self {
        match Self::of_word(value) {
            Some(kind) => kind,
            None if quench_edge::direct_index(value.to_bits(), quench_edge::Family::String)
                .is_some() =>
            {
                Self::STRING
            }
            None => Self::of_cell(heap, value),
        }
    }

    /// The kind of one operand its word decides: int32 and double by their tags, an object or array
    /// record by its handle's family, and `null`, `undefined` or a Boolean outside the heap. `None`
    /// for a string or a cell, which `of` reads.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn of_word(value: Value) -> Option<Self> {
        if value.as_int().is_some() {
            Some(Self::INT32)
        } else if quench_edge::is_double(value.to_bits()) {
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
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn of_pair(
        heap: quench_runtime::vm::tier_queries::HeapReads<'_>,
        left: Value,
        right: Value,
    ) -> Self {
        let kinds = Self::of(heap, left).join(Self::of(heap, right));
        if kinds == Self::INT32 {
            kinds.join(Self::WIDENED)
        } else {
            kinds
        }
    }
}

#[quench_macros::ext(CallEntryOps1)]
impl CallEntry {
    /// Whether a call that does not answer it otherwise activates the target as its registers
    /// alone (`activate_in_lane`): a leaf's every call but the plain one does.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn activates(self) -> bool {
        matches!(
            self,
            Self::Activates | Self::Leaf | Self::CaptureLeaf | Self::ContextLeaf | Self::ThisLeaf
        )
    }

    /// The leaf entry of a body whose records read the context as `form` says.
    #[inline]
    pub fn leaf(form: LeafForm) -> Self {
        match form {
            CONTEXT_LEAF => Self::ContextLeaf,
            CAPTURE_LEAF => Self::CaptureLeaf,
            THIS_LEAF => Self::ThisLeaf,
            _ => Self::Leaf,
        }
    }

    /// The form of a leaf entry, `NOT_LEAF` for any other.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn leaf_form(self) -> LeafForm {
        match self {
            Self::Leaf => PLAIN_LEAF,
            Self::CaptureLeaf => CAPTURE_LEAF,
            Self::ContextLeaf => CONTEXT_LEAF,
            Self::ThisLeaf => THIS_LEAF,
            _ => NOT_LEAF,
        }
    }
}

#[quench_macros::ext(ScriptCallEntryOps)]
impl Vm {
    /// The cached frameless target of a lane call to `callee`, if resolved, in place: its
    /// cache entry, which a call reads field by field
    /// where it uses them rather than holding a copy in registers. The cache is boxed, so
    /// the entry stays put; it holds this target until the next resolution or collection
    /// replaces it, which no activation makes.
    #[inline(always)] // AUDIT(TOD-2539 #66) open work order (do it, then delete this comment; never delete it unfixed): Express the script_call_* misses as staged miss plans generated with generated_row!; this lookup should feed those plans.
    fn script_call_entry(&self, callee: Value) -> Option<*const ScriptCallTarget> {
        self.script_call_index(callee)
            .map(|index| &self.lane_stack.resolved.script_targets[index] as *const ScriptCallTarget)
    }

    /// The index of `script_call_entry`'s entry in `LaneStack::resolved.script_targets`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn script_call_index(&self, callee: Value) -> Option<usize> {
        let set = self.lane_stack.resolved.script_targets.set(callee)?;
        // The set's two ways, tested in turn: an array iterator here compiled to an
        // out-of-line search on every call.
        let other = set | 1;
        if self.script_call_admits(set, callee) {
            Some(set)
        } else {
            self.script_call_admits(other, callee).then_some(other)
        }
    }

    /// Whether `LaneStack::resolved.script_targets` entry `index` holds `callee`'s target for this
    /// generation and the running program: the search's test, which a link makes once.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn script_call_admits(&self, index: usize, callee: Value) -> bool {
        self.lane_stack
            .resolved
            .script_targets
            .entries
            .get(index)
            .is_some_and(|cached| {
                cached.callee == callee && cached.admission.admits(self.lane_stack.admission)
            })
    }

    /// Whether entry `index` holds `callee`'s target: the one identity compare a linked call makes. Every
    /// entry is a fact of its callee's identity (program included), and the event that breaks a fact
    /// empties the cache (`LaneStack::clear_script_targets`), so no admission compare is needed here.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn script_call_holds(&self, index: usize, callee: Value) -> bool {
        self.lane_stack
            .resolved
            .script_targets
            .entries
            .get(index)
            .is_some_and(|cached| cached.callee == callee)
    }
}

#[quench_macros::ext(ScriptTargetSetOps)]
impl quench_runtime::vm::engine_types::ScriptTargets {
    /// The first entry of `callee`'s set, when it names a heap cell; the set's other entry
    /// follows it (`| 1`). The set is the shared direct-mapped index of the heap index
    /// (`shape_memo::direct_mapped_index`): a family's closures take indices at a fixed
    /// stride, which a multiplicative hash of the index alone crowds into a few sets.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn set(&self, callee: Value) -> Option<usize> {
        Some(
            quench_runtime::vm::shape_memo::direct_mapped_index_by_shift(
                callee.heap_index()?,
                self.set_shift,
            ) * quench_runtime::vm::engine_types::SCRIPT_TARGET_WAYS,
        )
    }
}
