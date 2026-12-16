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

/// `ScriptCallTarget::forms`: `new` activates a derived class constructor (`TARGET_CONSTRUCTS`), whose
/// `this` starts uninitialized and is bound by its `super(...)`, so it takes no receiver of its own.
pub(super) const TARGET_DERIVED: u8 = 128;

#[quench_macros::ext(ScriptCallTargetOps1)]
impl ScriptCallTarget {
    /// The closure environment and captures pointer its activation's window holds
    /// (`CONTEXT_ENV`, `CONTEXT_CAPTURE`): a direct call row writes them (`CallRecord::env`, `capture`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn context_words(&self) -> (u64, u64) {
        (self.env.to_bits(), self.capture.expose_provenance() as u64)
    }

    /// `new` may activate it too (`Vm::inline_constructible`).
    #[inline]
    fn constructs(&self) -> bool {
        self.forms & TARGET_CONSTRUCTS != 0
    }

    /// `new` activates a derived class constructor, whose `this` its `super(...)` binds.
    #[inline]
    fn derives(&self) -> bool {
        self.forms & TARGET_DERIVED != 0
    }

    /// `new` activates it over an environment window.
    #[inline]
    fn constructs_in_environment(&self) -> bool {
        self.forms & TARGET_CONSTRUCTS_IN_ENVIRONMENT != 0
    }

    /// `new` may run its body as the stores alone (`Function::only_initializes_this_fields`).
    #[inline]
    fn initializes(&self) -> bool {
        self.forms & TARGET_INITIALIZES != 0
    }

    /// The registers its activation starts with their initial value: `fill`, exact below
    /// `u8::MAX`, else every register.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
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
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn drops_extra_arguments(&self) -> bool {
        !matches!(self.this_binding, ThisBinding::Sloppy)
    }

    /// It keeps the values it was passed for a forwarded `arguments`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn forwards(&self) -> bool {
        matches!(self.entry, CallEntry::Keeps | CallEntry::Gathers)
    }

    /// Its activation's return settles its call's promise (`Completion::SettlesPromise`).
    #[inline]
    fn settles(&self) -> bool {
        self.entry == CallEntry::Settles
    }

    /// Its settling activation holds an environment window (`TARGET_SETTLES_IN_ENVIRONMENT`).
    #[inline]
    fn settles_in_environment(&self) -> bool {
        self.forms & TARGET_SETTLES_IN_ENVIRONMENT != 0
    }
}

pub(crate) use crate::compiled::lane_methods::AdmissionOps1;

#[quench_macros::ext(ScriptCallTargetOps2)]
impl ScriptCallTarget {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn generation(&self) -> ScriptGeneration {
        self.admission.generation()
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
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
    /// Record `target` first in its set, the entry it displaces moving second; a cache that
    /// has displaced more live targets than it holds grows, empty, before recording it, up to
    /// `most` entries.
    fn remember(&mut self, mut target: ScriptCallTarget, numeric: bool, most: usize) {
        // No entry is proved before a plain call's link proves it (`Admission::UNPROVEN`).
        target.admission.0 |= Admission::UNPROVEN;
        let Some(set) = self.set(target.callee) else {
            return;
        };
        if self.entries.is_empty() {
            *self = Self::with_len(SCRIPT_CALL_TARGETS_INITIAL);
        }
        if self.entries[set].callee != target.callee {
            if self.entries[set | 1].generation() == target.generation() {
                self.displaced += 1;
            }
            self.displace(set);
        }
        self.record(set, target, numeric);
        if self.displaced > self.entries.len() && self.entries.len() < most {
            *self = Self::with_len(self.entries.len() * SCRIPT_CALL_TARGETS_GROWTH);
            self.remember(target, numeric, most);
        }
    }
}

// A plan's values fill a receiver's inline slots (`ConstructPlan::allocate`).
const _: () = assert!(INLINE_PROPERTY_COUNT <= CONSTRUCT_PLAN_FIELDS);

const _: () = assert!(CONSTRUCT_PLANS.is_power_of_two());

#[test]
fn target_storage_follows_resolution_in_each_program_domain() {
    let mut calls = quench_runtime::vm::engine_types::ResolvedCalls::default();
    let mut target = EMPTY_SCRIPT_CALL_TARGET;
    // Only the heap index is used by the set projection.
    target.callee = Value::direct_object(7);
    target.function = 23;
    let local = &mut calls.script_targets;
    let cross = &mut calls.cross_targets;
    let slot = local.set(target.callee).unwrap();
    assert!(local.entries.is_empty());
    assert!(local.linked(slot, target.callee).is_none());
    local.remember(target, false, SCRIPT_CALL_TARGETS_INITIAL);
    assert_eq!(local.set(target.callee), Some(slot));
    assert!(local.linked(slot, target.callee).is_some());
    assert!(local.for_function(target.function).is_some());
    cross.clear();
    assert!(cross.entries.is_empty());
    assert!(cross.linked(slot, target.callee).is_none());
    cross.remember(target, true, SCRIPT_CALL_TARGETS_INITIAL);
    local.clear();
    assert!(local.linked(slot, target.callee).is_none());
    assert!(local.for_function(target.function).is_none());
    assert!(cross.linked(slot, target.callee).is_some());
    assert!(cross.for_function(target.function).is_none());
}
