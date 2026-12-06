//! Loop regions: loop sites, the regions compiled from them and the loop tier.

use super::*;

/// A loop the shared compiler may run natively: the region its backward jump
/// closes, the jump's distance to the header record, and the tier's state for it.
pub struct LoopSite {
    /// The bytecode function whose lane view owns this site. A lane activation may be
    /// frameless, so the VM frame's function is not necessarily the one taking this edge.
    pub function: u32,
    /// Observe backedge work for the JS function tier when OSR rejected this loop. These
    /// sites never attempt native loop code; the shared function compiler owns promotion.
    pub promotion_only: bool,
    /// First analysis failure, when admission did not produce a region.
    pub analysis_failure: Option<RegionAnalysisFailure>,
    /// Static effectful calls that leave native code at their exact PC.
    pub call_boundary_pcs: Box<[u32]>,
    /// The admitted region; a loop whose calls run inlined makes its region once it is hot
    /// (`inlining_region_in_lane`), when its callees are known.
    pub region: std::cell::OnceCell<LoopRegion>,
    /// One guarded-inline attempt for an admitted call-boundary region, before compiling.
    /// Failure retains the original exact-PC effect boundary.
    pub inline_region: std::cell::OnceCell<Option<Box<LoopRegion>>>,
    /// The loop's header and backward jump PCs.
    pub header: u32,
    pub backedge: u32,
    pub jump: isize,
    /// The header record's own handler while the site holds that record
    /// (`loop_header_miss`), which enters the loop's native code wherever control arrives at
    /// the header; null otherwise.
    pub header_handler: std::cell::Cell<*const ()>,
    /// Whether the site may hold its header record (`loop_hold_header_in_lane`): one that is
    /// no call record, whose `call_link` names a call target, and the header of no other
    /// site. The record's `call_link` then names the site.
    pub hookable: bool,
    /// Backward jumps taken in the interpreter, counted up to `needed`, and one past it once the
    /// tier model has admitted the compile (`LoopSite::interprets`).
    pub taken: std::cell::Cell<u32>,
    /// The backward jumps the interpreter takes before the model weighs the compile: the warm-up
    /// first, then what the model finds the compile needs (`loop_model::admission_taken`).
    pub needed: std::cell::Cell<u32>,
    /// Whether the site still enters native code: until its runs and declined entries cost more
    /// than their iterations save (`LoopSite::note_run`).
    pub entering: std::cell::Cell<bool>,
    /// The sites of the function whose loops enclose this one (`install_loop_sites`), set once the
    /// sites are boxed: the same storage the records name the sites by, which lives as long as the lane view.
    pub enclosing: std::cell::OnceCell<Box<[*const LoopSite]>>,
    /// Entries declined in a row since the last native run, and the entries still to pass to the
    /// interpreter before the next attempt (`LoopSite::note_decline`): a decline whose cause
    /// persists costs attempts logarithmic in the iterations, not one per iteration.
    pub declines_in_row: std::cell::Cell<u8>,
    /// The attempts that entered nothing, by reason (`count_decline`, `RegionDecline`).
    pub declines: [std::cell::Cell<u64>; RegionDecline::COUNT],
    pub skipped_entries: std::cell::Cell<u32>,
    /// Whether this VM requested OSR diagnostics when its lane view was derived.
    pub diagnostics: bool,
    /// The thresholds its VM's tier controllers read.
    pub tiers: &'static Tiers,
    pub counters: LoopSiteCounters,
    pub tier: std::cell::RefCell<LoopTier>,
    /// The function's lane body planned to start at this loop's header (`run_loop_body`).
    pub body: std::cell::RefCell<LoopBody>,
    /// The header dispatches that found the body idle (`plan_loop_body`), each an iteration
    /// of the interpreter's or a region's entry, and the iterations the loop takes before its
    /// body is planned again (`loop_model::body_taken`, at the size its last plan had).
    pub body_seen: std::cell::Cell<u64>,
    /// The header dispatches an idle body still waits for before its plan (`LoopSite::body_waits`).
    pub body_wait: std::cell::Cell<u64>,
    /// Whether a call boundary no region runs made the loop a body's (`loop_body::offer_body`).
    pub body_offered: std::cell::Cell<bool>,
    /// The compile this site was last refused under (`LoopSite::refuse_warming`).
    pub refusal: LoopRefusal,
    /// Whether an enclosing admitted loop still enters (`LoopSite::inside_admitted_loop`); false once none does.
    pub enclosed: std::cell::Cell<bool>,
}

/// The counts a loop site keeps of the runs, entries, exits and compiles it made, which the
/// diagnostics report and the tier model reads.
#[derive(Default)]
pub struct LoopSiteCounters {
    pub lane_backedge_count: std::cell::Cell<u64>,
    pub native_entry_attempts: std::cell::Cell<u64>,
    pub native_region_runs: std::cell::Cell<u64>,
    /// Bodies published for this loop (`plan_loop_body`) and runs of them (`run_loop_body`).
    pub tier_ups: std::cell::Cell<u64>,
    pub body_runs: std::cell::Cell<u64>,
    pub entry_guard_misses: std::cell::Cell<u64>,
    pub native_exits: std::cell::Cell<u64>,
    pub widenings: std::cell::Cell<u64>,
    pub compile_attempts: std::cell::Cell<u64>,
    pub compile_successes: std::cell::Cell<u64>,
}

/// The body epoch (`LaneView::body_epoch`) a refused compile was refused under, the back edges
/// still plain under it, and the wait that last refusal set.
pub struct LoopRefusal {
    pub epoch: std::cell::Cell<u32>,
    /// The view that refused it: the site lies in that view, so its epoch is read through this pointer.
    pub view: std::cell::Cell<*const LaneView>,
    pub wait: std::cell::Cell<u32>,
    pub span: std::cell::Cell<u32>,
}

/// A loop's admissible region and the facts its entry needs.
pub struct LoopRegion {
    pub header: u32,
    pub backedge: u32,
    /// The Number registers; a register's index here names its entry definition (`Webs`).
    pub numbers: Vec<Register>,
    /// Registers with a tagged value lifetime; each web owns its representation.
    pub tagged: Vec<Register>,
    /// Per-value roles when an overwritten physical slot carries unrelated types.
    /// The original slots and PCs remain the authority for entry and recovery.
    /// The arrays, in entry-record order. Entry admits one the region writes only when it is
    /// dense (`Vm::dense_array_length`), owns its backing alone, and no prototype of it holds
    /// an index (`Vm::prototypes_hold_no_index`).
    pub arrays: Vec<ArrayUse>,
    /// The depth-0 capture slots `LoadCapture` reads and the region does not store, in
    /// entry-record order.
    pub captures: Vec<u16>,
    /// The depth-0 capture slots the region both reads and stores: no entry snapshot holds
    /// them, so each read takes the lane's own lookup where it runs.
    pub stored_captures: Vec<u16>,
    /// The cached data fields the region reads, in entry-record order: a field read
    /// through another's value follows it (`intern_field`).
    pub fields: Vec<FieldUse>,
    /// The field each `GetField` of the region reads, by offset from the header.
    pub field_reads: Vec<Option<usize>>,
    /// Reads whose direct register receiver is redefined in this loop. These use a
    /// side-effect-free field-cache callout at the instruction instead of an entry snapshot.
    pub dynamic_field_reads: Vec<Option<usize>>,
    /// The array registers the region defines: each access reads the array its register
    /// holds then, from the array's record, and only a present
    /// element below the backing's length, which no prototype answers, stays native.
    pub dynamic_arrays: std::collections::BTreeSet<Register>,
    /// Existing own-data Number slots stored by the region, by offset from its header.
    pub field_stores: Vec<Option<usize>>,
    /// Own-data stores whose receiver the region redefines, by offset from its header: each
    /// stores through the VM's cached store (`OSR_FIELD_STORE`), so every read of the same
    /// name in the region reads the receiver's current slot (`dynamic_field_reads`).
    pub dynamic_field_stores: Vec<Option<(crate::bytecode::Atom, u16)>>,
    /// Receivers and cache sites whose flat slots are guarded before native entry.
    pub field_store_sites: Vec<FieldStore>,
    /// The registers that hold a field's value at every read (`held_registers`), with the
    /// path they hold and that field's index.
    pub held: std::collections::BTreeMap<Register, (FieldPath, usize)>,
    /// Nullish equality branches against `null` or `undefined` that read an unchanged
    /// tagged register directly from the activation's rooted register file, by offset from the header.
    pub identity_branches: Vec<Option<IdentityBranch>>,
    /// The region's instructions, from the header.
    pub instructions: Vec<WideInstruction>,
    /// The Number constants the region reads, by constant index.
    pub constants: Vec<Option<f64>>,
    /// The function's live registers before each instruction (`compile::liveness`), when
    /// liveness covers it; for an inlining region, by its own PCs (`Inlining`). A plain
    /// region shares its function's masks (`ResidualProgram::shared_register_root_masks`).
    pub live: Option<std::rc::Rc<crate::compile::liveness::RegisterMasks>>,
    /// Where an inlining region's instructions come from, when the region inlines calls.
    pub inlining: Option<Box<Inlining>>,
    /// Whether its iterations leave natively (at a call no row completes, a throw), so only the stencil tier
    /// takes it, which lowers each instruction: Cranelift never compiles it (`osr_loop::admit_region`).
    pub stencil_only: bool,
}

/// What a loop site has of its body.  // AUDIT(TOD-2542 #64) open work order (do it, then delete this comment; never delete it unfixed): merge this and LoopTier into one LoopSite enum (Idle, Compiling{pending,poll}, Published{method,tier}, Declined) with one wait field.
pub enum LoopBody {
    /// Not yet compiled: where its earlier bodies' leaves went (`stuck`) is the next one's
    /// feedback, over `attempts` bodies.
    Idle {
        stuck: LaneLeaves,
        attempts: u8,
    },
    /// Its code compiling on the code generator's thread; `wait` counts the backedges left
    /// before the next look.
    Compiling {
        pending: Box<dyn std::any::Any>,
        wait: u16,
        stuck: LaneLeaves,
        attempts: u8,
    },
    /// `exits` counts its runs that left inside the loop, and `leaves` says where they went.
    /// `runs` counts its runs, those that left inside the loop among them.
    Ready {
        method: std::rc::Rc<PublishedLaneMethod>,
        runs: u32,
        exits: u16,
        leaves: LaneLeaves,
        stuck: LaneLeaves,
        attempts: u8,
    },
    Declined,
}

/// A loop site's compilations: the current code, if any, the compile under way, the element
/// views both assume (those the latest entry found), and the values earlier code found were
/// no `i32`, which the next compilation holds as `f64`s.
#[derive(Default)] // AUDIT(TOD-2542 #64) open work order (do it, then delete this comment; never delete it unfixed): fold this struct into LoopSite's variants; its wait counter duplicates the one in LoopBody::Compiling.
pub struct LoopTier {
    pub views: ElementViews,
    pub code: Option<Rc<crate::code_dependencies::PublishedCode<CompiledOsrRegion>>>,
    /// The compile under way, and the entries left before the next look for its code
    /// (`Tiers::lane_body`'s `compile_poll_interval`, as a lane body's).
    pub pending: Option<Box<dyn std::any::Any>>,
    pub wait: u16,
    pub compilations: u32,
    /// Native runs of the region and the iterations they took: the loop's mean trip count.
    pub runs: u32,
    pub iterations: u64,
    /// Entries the guards declined: each paid for the entry's guards and ran no iteration.
    pub declined: u32,
    /// Each operation the code left at, with its leaves so far; and those whose int32
    /// speculation the next compilation drops (`lane_region`'s `generic`), sorted.
    pub leaves: Vec<(usize, u16)>,
    pub widened: Vec<usize>,
    /// The element reads among them that left again as Numbers, which the next compilation reads untyped.
    pub abandoned: Vec<usize>,
    /// The field stores the code left at often enough once, which the next compilation planned
    /// again from their sites' caches (`left_store`), sorted.
    pub refed: Vec<usize>,
    /// Entries the published code's guards declined in a row, and whether the next compilation
    /// versions no loop bound on entry (`RegionPlan::entry_bounds`): a loop that appends past its
    /// bound misses every versioned entry.
    pub entry_misses: u16,
    pub unbounded: bool,
    /// Runs in a row that left inside the loop before its first backward edge (`LoopTier::weigh_run`): code that
    /// pays its entry for no iteration, whose site gives up its native code past `widen_after_leaves` of them.
    pub fruitless: u16,
    /// Whether the current code (or the compile under way) is a b-jit region the default mode
    /// picked (`loop_model::base_region`), which moves to u-jit once its iterations repay that
    /// compile (`promote`).
    pub base: bool,
    /// The iterations at which a b-jit region is due to move to u-jit (`loop_model::promotion_taken`),
    /// where the default mode picked b-jit for the region; none where u-jit never gets ahead.
    pub promote_at: Option<u64>,
    /// Whether the site moves from its b-jit region to u-jit (`promote`): the stencil code runs
    /// until the u-jit region publishes in its place.
    pub promoting: bool,
    /// The entries up to which the site is known to repay its native code (`LoopSite::settle`):
    /// the iterations only add, so until the entries pass this count the check is not due.
    pub settle_at: u64,
    /// The current code's native runs and those that left inside the loop: what the u-jit region a
    /// promotion publishes is measured against (`LoopTier::weigh_run`).
    pub tier_runs: u32,
    pub tier_left: u32,
    /// The current code's entries its guards declined, which ran no iteration (`LoopTier::weigh_declines`).
    pub tier_declined: u32,
    /// The b-jit region's share of runs that left, per mille, measured when the u-jit region took its
    /// place; none before a promotion publishes.
    pub base_left_permille: Option<u32>,
    /// Whether the u-jit region left more often than the b-jit region it replaced: the site keeps the
    /// b-jit region from then on (`loop_model::base_region` is not asked again).
    pub demoted: bool,
    /// Whether BaseJIT declined the site's b-jit region in the default mode: the site compiles u-jit regions only.
    pub stencil_declined: bool,
}

/// A loop a region runs itself (`VectorRegion::looping`): its closing jump's comparison of
/// register `left` and `right`, and the bank registers boxed before leaving from a repeated
/// iteration, where registers the first iteration had not yet entered may be newer in the
/// bank than in their slots.
#[derive(Clone, Copy)]
pub struct RegionLoop {
    pub comparison: I32BinaryOperator,
    pub left: u16,
    pub right: I32Right,
    pub carried: Leave,
}

impl LoopRegion {
    #[inline]

    pub fn call_boundary_pcs(&self) -> Vec<u32> {
        self.instructions
            .iter()
            .enumerate()
            .filter(|(_, instruction)| crate::staged::calls_ordinary(instruction.op()))
            .map(|(offset, _)| self.header.saturating_add(offset as u32))
            .collect()
    }
}

impl LoopSite {
    #[inline]

    pub fn active_region(&self) -> Option<&LoopRegion> {
        self.inline_region
            .get()
            .and_then(|region| region.as_deref())
            .or_else(|| self.region.get())
    }

    #[inline]

    pub fn is_admitted(&self) -> bool {
        !self.promotion_only
            && self
                .analysis_failure
                .is_none_or(|failure| failure.is_call_boundary())
    }
}

impl LoopSite {
    /// Whether the model has admitted the compile.
    #[inline]
    pub fn is_hot(&self) -> bool {
        self.taken.get() > self.needed.get()
    }
}

impl LoopTier {
    #[inline]

    pub fn is_published(&self) -> bool {
        self.code.as_ref().is_some_and(|code| code.is_published())
    }
}
