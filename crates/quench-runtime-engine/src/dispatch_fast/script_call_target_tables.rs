//! Script call targets: their flags, admission and the target tables a call site caches.

use super::*;

/// `ScriptCallTarget::forms`: `new` may activate it.
pub(super) const TARGET_CONSTRUCTS: u8 = 1;

/// `ScriptCallTarget::forms`: `new` may run its body as the stores alone.
pub(super) const TARGET_INITIALIZES: u8 = 2;

/// `ScriptCallTarget::forms`: a rest body (`CallEntry::Gathers`) that keeps the values it was
/// passed, for a kept `arguments` (`CallPlan::keeps_arguments`) or legacy reflection of a
/// sloppy function's; any other's rest array holds every value past its parameters.
pub(super) const TARGET_GATHERS_KEEPING: u8 = 4;

/// `ScriptCallTarget::forms`: a rest body whose rest parameter only `RestGet` and
/// `RestLength` read (`Function::rest_view`): a plain call's activation keeps the values
/// passed and makes no rest array (`LaneWindowCall::gathering`).
pub(super) const TARGET_REST_VIEW: u8 = 8;

/// `ScriptCallTarget::forms`: an arrow that may read its maker's implicit bindings
/// (`Function::arrow_reads_implicit_bindings`), whose sibling closures read their own
/// lexical `this` (`sibling_closure_target`).
pub(super) const TARGET_READS_IMPLICIT: u8 = 16;

/// `ScriptCallTarget::forms`: a settling target (`CallEntry::Settles`) whose body activates
/// over an environment window (`activate_environment_in_lane`): an async body whose locals and
/// closures ride the window (`CallPlan::suspended_environment`).
pub(super) const TARGET_SETTLES_IN_ENVIRONMENT: u8 = 32;

/// `ScriptCallTarget::forms`: `new` activates it over an environment window
/// (`LaneEnvironmentCall`): an environment body's, and a base class constructor's whose calls
/// take a frame (`CallPlan::environment_activation`).
pub(super) const TARGET_CONSTRUCTS_IN_ENVIRONMENT: u8 = 64;

#[quench_macros::ext(ScriptCallTargetOps1)]
impl ScriptCallTarget {
    #[inline]
    pub(crate) fn this_binding(&self) -> ThisBinding {
        self.binding.this_binding()
    }

    #[inline]
    pub(crate) fn leaf_class(&self) -> LeafReadClass {
        self.binding.leaf_class()
    }

    /// The closure environment and captures pointer its activation's window holds
    /// (`CONTEXT_ENV`, `CONTEXT_CAPTURE`): a direct call row writes them (`CallRecord::env`, `capture`).
    #[inline(always)]
    pub(crate) fn context_words(&self) -> (u64, u64) {
        (self.env.to_bits(), self.capture.expose_provenance() as u64)
    }

    /// `new` may activate it too (`Vm::inline_constructible`).
    #[inline(always)]
    fn constructs(&self) -> bool {
        self.forms & TARGET_CONSTRUCTS != 0
    }

    /// `new` activates it over an environment window.
    #[inline(always)]
    fn constructs_in_environment(&self) -> bool {
        self.forms & TARGET_CONSTRUCTS_IN_ENVIRONMENT != 0
    }

    /// `new` may run its body as the stores alone (`Function::only_initializes_this_fields`).
    #[inline(always)]
    fn initializes(&self) -> bool {
        self.forms & TARGET_INITIALIZES != 0
    }

    /// The registers its activation starts with their initial value: `fill`, exact below
    /// `u8::MAX`, else every register.
    #[inline(always)]
    fn entry_registers(&self) -> usize {
        if self.fill < u8::MAX {
            usize::from(self.fill)
        } else {
            usize::from(self.registers)
        }
    }

    /// No legacy `arguments` reflection observes its activation: a strict function's or an
    /// arrow's (`Function::has_restricted_legacy_caller_access`), which its `this` binding
    /// names. A call passing values past its parameters need not keep them, as its frame
    /// would not (`Vm::initialize_frame_invocation`); a sloppy function's keeps them.
    #[inline(always)]
    fn drops_extra_arguments(&self) -> bool {
        !matches!(self.this_binding(), ThisBinding::Sloppy)
    }

    /// It keeps the values it was passed for a forwarded `arguments`.
    #[inline(always)]
    fn forwards(&self) -> bool {
        matches!(self.entry, CallEntry::Keeps | CallEntry::Gathers)
    }

    /// Its activation's return settles its call's promise (`Completion::SettlesPromise`).
    #[inline(always)]
    fn settles(&self) -> bool {
        self.entry == CallEntry::Settles
    }

    /// Its settling activation holds an environment window (`TARGET_SETTLES_IN_ENVIRONMENT`).
    #[inline(always)]
    fn settles_in_environment(&self) -> bool {
        self.forms & TARGET_SETTLES_IN_ENVIRONMENT != 0
    }
}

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

#[quench_macros::ext(ScriptCallTargetOps2)]
impl ScriptCallTarget {
    #[inline(always)]
    fn generation(&self) -> ScriptGeneration {
        self.admission.generation()
    }

    #[inline(always)]
    pub(crate) fn program(&self) -> ProgramId {
        self.admission.program()
    }
}


/// The size a script call cache entry keeps, one cache line, which each call reads.
pub(super) const SCRIPT_CALL_TARGET_BYTES: usize = 64;

const _: () = assert!(std::mem::size_of::<ScriptCallTarget>() <= SCRIPT_CALL_TARGET_BYTES);

/// Entries of the script call cache, in sets of `SCRIPT_TARGET_WAYS` that a hash of the
/// callee's heap index picks (`ScriptTargets::set`), at most, under each memory policy
/// (`MemoryPolicy` order): Express's router calls a matcher closure per layer, some 400
/// distinct callees a request, which 256 entries thrashed (Callgrind: 2.4% of a ping request
/// re-resolving). 1024 still met conflicts in their two-way sets, re-resolving 34 callees a
/// body request (~380 instructions each); 4096 (256 KiB per table, reached only by a cache
/// that keeps displacing live targets) cut express body and ping 1.3% (Callgrind, per
/// request). Memory-first stops at 1024: a long run that displaces a few targets at a time
/// reaches the larger size too (EarleyBoyer, both tables: +220 KiB anonymous peak).
pub(super) const SCRIPT_CALL_TARGETS: [usize; quench_runtime::MemoryPolicy::ALL.len()] =
    [4096, 1024];

pub(super) const SCRIPT_CALL_TARGETS_GROWTH: usize = 4;

const _: () = {
    assert!(
        SCRIPT_CALL_TARGETS_INITIAL.is_power_of_two()
            && SCRIPT_CALL_TARGETS_GROWTH.is_power_of_two()
    );
    let mut policy = 0;
    while policy < SCRIPT_CALL_TARGETS.len() {
        let most = SCRIPT_CALL_TARGETS[policy];
        assert!(
            most.is_power_of_two()
                && SCRIPT_CALL_TARGETS_INITIAL <= most
                && most <= NO_CALL_LINK as usize
        );
        policy += 1;
    }
};

const _: () = assert!(SCRIPT_TARGET_WAYS == 2);

#[quench_macros::ext(ScriptTargetsOps1)]
impl ScriptTargets {
    /// The first entry of `callee`'s set, when it names a heap cell; the set's other entry
    /// follows it (`| 1`). The set is the shared direct-mapped index of the heap index
    /// (`shape_memo::direct_mapped_index`): a family's closures take indices at a fixed
    /// stride, which a multiplicative hash of the index alone crowds into a few sets.
    #[inline(always)]
    fn set(&self, callee: Value) -> Option<usize> {
        Some(
            quench_runtime::vm::shape_memo::direct_mapped_index_by_shift(
                callee.heap_index()?,
                self.set_shift,
            ) * SCRIPT_TARGET_WAYS,
        )
    }

    /// Record `target` first in its set, the entry it displaces moving second; a cache that
    /// has displaced more live targets than it holds grows, empty, before recording it, up to
    /// `most` entries.
    fn remember(&mut self, mut target: ScriptCallTarget, most: usize) {
        // No entry is proved before a plain call's link proves it (`Admission::UNPROVEN`).
        target.admission.0 |= Admission::UNPROVEN;
        let Some(set) = self.set(target.callee) else {
            return;
        };
        if self.entries[set].callee != target.callee {
            if self.entries[set | 1].generation() == target.generation() {
                self.displaced += 1;
            }
            self.entries[set | 1] = self.entries[set];
        }
        self.entries[set] = target;
        if self.displaced > self.entries.len() && self.entries.len() < most {
            *self = Self::with_len(self.entries.len() * SCRIPT_CALL_TARGETS_GROWTH);
            self.remember(target, most);
        }
    }

    /// Updates `callee`'s cached entry leaf class in place under `admission`, when still present.
    pub(super) fn set_leaf_class(
        &mut self,
        callee: Value,
        admission: Admission,
        leaf: LeafReadClass,
    ) {
        let Some(set) = self.set(callee) else {
            return;
        };
        for slot in [set, set | 1] {
            let entry = &mut self.entries[slot];
            if entry.callee == callee && entry.admission.admits(admission) {
                entry.binding = entry.binding.with_leaf_class(leaf);
                return;
            }
        }
    }
}

const _: () = assert!(FUNCTION_TARGETS.is_power_of_two());

// A plan's values fill a receiver's inline slots (`ConstructPlan::allocate`).
const _: () = assert!(INLINE_PROPERTY_COUNT <= CONSTRUCT_PLAN_FIELDS);

const _: () = assert!(CONSTRUCT_PLANS.is_power_of_two());
