//! A program's context and layout records, and the call and construct target tables.

use super::*;

/// What making a program the executing one reads (`Vm::program_context`): its residual, lane
/// views, constants, cache layout and field cache entries, derived once and again only after
/// something they come from changed (`ProgramStore::context_epoch`), so a switch between
/// programs, as a cross-program call and its return make, looks nothing up and copies no
/// layout. Boxed per program (`Vm::program_contexts`), so its address holds.
pub struct ProgramContext {
    /// The `ProgramStore::context_epoch` it was derived at.
    pub(in crate::vm) epoch: u64,
    /// The program's residual; null for a program the store does not hold.
    pub code: *const crate::bytecode::ResidualProgram,
    /// Its lane views by function; a null slice until the program's view table exists
    /// (`Vm::program_context_in_lane`), which a program the lane never enters never makes.
    pub views: *const [program_store::LaneViewCell],
    pub constants: *const [Value],
    pub(in crate::vm) layout: ProgramCacheLayout,
    pub(in crate::vm) field_entries: *const <FieldCache as site_table::SiteEntry>::Stored,
}

impl ProgramContext {
    /// A context no epoch matches: the active one before any program is.
    pub(in crate::vm) fn idle() -> Self {
        Self {
            epoch: u64::MAX,
            code: std::ptr::null(),
            views: std::ptr::slice_from_raw_parts(std::ptr::null(), 0),
            constants: &[],
            layout: ProgramCacheLayout::default(),
            field_entries: std::ptr::null(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::vm) struct ProgramCacheLayout {
    pub(in crate::vm) field_base: usize,
    pub(in crate::vm) method_base: usize,
    pub(in crate::vm) object_base: usize,
    /// How many sites of each kind the program's ranges hold from those bases.
    pub(in crate::vm) sites: crate::bytecode::CacheSiteCounts,
    /// The field cache index of the program's shared overflow site, when its sites
    /// outnumber the 16-bit site space (`SHARED_UNCACHED_SITE`); nothing is cached there.
    pub(in crate::vm) shared_uncached_field: Option<usize>,
}

impl ProgramCacheLayout {
    pub(in crate::vm) fn shared_uncached_field(
        field_base: usize,
        field_sites: u16,
    ) -> Option<usize> {
        (field_sites > crate::bytecode::SHARED_UNCACHED_SITE)
            .then(|| field_base + usize::from(crate::bytecode::SHARED_UNCACHED_SITE))
    }
}

/// Entries of the in-loop call target cache, indexed by the callee's heap index.
pub const CALL_TARGET_CACHE_SIZE: usize = 64;

const _: () = assert!(CALL_TARGET_CACHE_SIZE.is_power_of_two());

/// A user function the dispatch loop may push in place (`Vm::in_loop_call_target`), or construct
/// in place (`construct`), valid for `callee` until collection, realm transition or heap reset
/// clears the cache. Its function kind, environment, realm and body are immutable during that
/// lifetime, so its classifications are computed once, when the entry is filled.
#[derive(Clone, Copy)]
pub struct InLoopCallTarget {
    pub callee: Value,
    pub program: ProgramId,
    pub function: u32,
    pub(in crate::vm) env: Value,
    pub(in crate::vm) push: InLoopPush,
    pub(in crate::vm) construct: ConstructKind,
}

/// How the dispatch loop pushes an in-loop callee.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::vm) enum InLoopPush {
    /// An ordinary body (`CallPlan::in_loop`), whose return is the call's value.
    Body,
    /// An async body (`CallPlan::settles_in_loop`, or one that may suspend), whose completion
    /// settles the promise the call returns and whose first suspension returns that promise
    /// to the caller; only a plain call pushes it.
    Settles,
    /// A callee the loop does not push as a call; its entry serves `new` (`ConstructKind`).
    Unpushed,
}

/// How `new` may push a cached callee in place (`Vm::inline_construct_target`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::vm) enum ConstructKind {
    /// Not admitted to an in-loop construction: `new` keeps `construct_value`.
    No,
    /// A base constructor (`Vm::inline_constructible`).
    Base,
    /// A derived class constructor (`Vm::inline_derived_constructible`).
    Derived,
}

pub(in crate::vm) const EMPTY_CALL_TARGET: InLoopCallTarget = InLoopCallTarget {
    callee: Value::UNDEFINED,
    program: ProgramId::MAIN,
    function: 0,
    env: Value::UNDEFINED,
    push: InLoopPush::Body,
    construct: ConstructKind::No,
};

/// A user function `new` may push in place, cached beside the call targets (`Vm::in_loop_constructor`),
/// with the same lifetime: its program, function and environment, and which in-place [[Construct]]
/// its body admits (`CONSTRUCT_BASE`, `CONSTRUCT_DERIVED`).
#[derive(Clone, Copy)]
pub(in crate::vm) struct ConstructTarget {
    pub(in crate::vm) callee: Value,
    pub(in crate::vm) program: ProgramId,
    pub(in crate::vm) function: u32,
    pub(in crate::vm) env: Value,
    pub(in crate::vm) admits: u8,
}

/// A base constructor body (`Vm::inline_constructible`).
pub(in crate::vm) const CONSTRUCT_BASE: u8 = 1;

/// A derived constructor body (`Vm::inline_derived_constructible`).
pub(in crate::vm) const CONSTRUCT_DERIVED: u8 = 2;

pub(in crate::vm) const EMPTY_CONSTRUCT_TARGET: ConstructTarget = ConstructTarget {
    callee: Value::UNDEFINED,
    program: ProgramId::MAIN,
    function: 0,
    env: Value::UNDEFINED,
    admits: 0,
};

/// A table of empty targets, which no binding matches: its function is the root, never a callee.
pub static NO_CALL_TARGETS: [InLoopCallTarget; CALL_TARGET_CACHE_SIZE] =
    [EMPTY_CALL_TARGET; CALL_TARGET_CACHE_SIZE];
