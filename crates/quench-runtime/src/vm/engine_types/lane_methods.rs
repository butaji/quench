//! Lane methods: a function's lane tier, its bodies, their history, statistics and dependencies.

use super::*;
use crate::vm::back_pressure::BackPressure;
use crate::vm::memo_entry::MemoEntry;
use crate::vm::pinned::Pinned;
use quench_rows::cost::{DependencyClass, Runs, Unit};
use quench_rows::Dep;

mod inputs;
pub(super) use inputs::record_departures;
mod leaves;
pub use leaves::LaneLeaves;

mod entry_facts;
pub use entry_facts::{BodyLocals, EntryFacts};

/// An array callback method's iteration a lane runs (`begin_array_iteration_in_lane`), one
/// entry per `Completion::ArrayStep` activation, innermost last: the loop's state and what
/// entering its callback's activation again for the next element reads.
#[derive(Clone, Copy)]
pub struct LaneArrayStep {
    pub iteration: crate::vm::array_indexed::ArrayIteration,
    /// The element the running callback was passed, at `index`: a filter keeps it, a find
    /// answers it.
    pub element: Value,
    pub index: usize,
    pub entry: PreparedEntry,
    /// Whether the iteration is a lane body's call (`body_array_iteration_in_lane`), whose
    /// completion ends the nested run the body made (`array_complete_in_lane`) instead of
    /// continuing the lane at the next record.
    pub to_body: bool,
    /// Where the step's callback is a plain activation (`push_array_step_in_lane`): its header,
    /// whose call record is the array steps' trampoline record (`CallbackTrampoline::step_call`)
    /// and whose caller base word is this entry's index in `LaneStack::steps`, with the
    /// callback's own call record and caller registers. `None` for a step whose callback is
    /// its record (a keeping callback, a lane body's iteration). A spill makes the header the
    /// record either way would push (`LaneStack::plain_frame`).
    pub header: Option<CallbackHeader>,
    /// The caller's records base, which the header's caller base word does not hold.
    pub caller_base: Ip,
}

/// The calls a body's code makes by callee entries, fixed when it is published: none; an AOT
/// image's proven calls (`DirectSite::Proven`, `AotImage::calls`), which name no callee but bind
/// shadow frames; or the direct callees its code names. A run reads the form, never re-derives it.
pub enum BodyCalls {
    None,
    Proven,
    Direct(Box<[DirectCallee]>),
}

impl BodyCalls {
    /// The form of `direct` callees, and of image `proven` calls where there are none.
    pub fn of(direct: Box<[DirectCallee]>, proven: bool) -> Self {
        match (direct.is_empty(), proven) {
            (false, _) => Self::Direct(direct),
            (true, true) => Self::Proven,
            (true, false) => Self::None,
        }
    }

    /// The callees the code names by their entries.
    pub fn callees(&self) -> &[DirectCallee] {
        match self {
            Self::Direct(direct) => direct,
            Self::None | Self::Proven => &[],
        }
    }

    /// Whether a run binds the shadow frames its calls push (`Vm::stack_words_in_lane`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn binds_frames(&self) -> bool {
        !matches!(self, Self::None)
    }
}

pub struct LaneMethod {
    /// What the entry reads of its function at publish (`EntryFacts`).
    pub entry_facts: EntryFacts,
    /// The slot observations and holder shapes its code relies on (`LaneDependencies`).
    pub dependencies: LaneDependencies,
    /// The Stable facts its code folded, each a dependency its publication takes.
    pub stable: StableFacts,
    /// The word its code reads at its invalidation points, set when it retires.
    pub invalidation: crate::code_dependencies::Invalidation,
    /// What its completing rows prove of the value it returns (`base_region::proofs::returns`): a caller's call row takes it
    /// as the destination's proof, and the body's retirement retires the caller (`DirectCallee::method`).
    pub returns: quench_facts::call_facts::ReturnFact,
    /// Its code, none for a body the system linker placed in the executable (`of_linked_base`).
    pub _code: Option<CodeMemory>,
    pub entry: BodyEntry,
    /// Where its code re-enters at each PC a control may enter (`base_region::resume`): the stub of each PC with a
    /// row of its own, by code offset from `_code`. Empty for a body whose code has no stubs (Cranelift code).
    pub resumes: ResumeTable,
    /// Where its scalar entry lies in the same code (`lane_region::scalar`), which a native call
    /// that proves its numeric arguments calls by the entry cell's `scalar` word.
    pub scalar: Option<usize>,
    /// Where its proven entry lies in the same code, with the entry types of the parameters it skips the guards of
    /// (`LoweredRegion::entry_types`): a direct caller that proves each argument has its type calls it
    /// (`EntryCell::proven_entry`).
    pub proven: Option<(usize, Box<[crate::typed_ir::Type]>)>,
    /// Where its row entries lie in the same code (`entry_rows` and its proven-arguments copy, a b-jit body's), which a
    /// b-jit direct call calls by the entry cell's `rows` and `proven` words; none for a Cranelift body.
    pub rows: Option<RowEntries>,
    pub recovery_space: LaneRecoverySpace,
    /// The lowering requires an owned, resumable poll-page capability.
    pub fault_poll: bool,
    /// Whether its code names shape ids as constants, which a shape compaction renumbers:
    /// the compaction unlinks it (`LaneView::invalidate_shape_bindings`), so no entry checks them.
    pub names_shapes: bool,
    /// The calls it runs inlined (`lane_unit::unit`), by frame.
    pub inlined: Vec<InlinedCall>,
    /// Its leaves, by place (`ExitTable`).
    pub exits: ExitTable,
    /// The exit census of its classified residual (`Residual::classify`): the leaves its code keeps, which the Jones
    /// census counts while the body is installed (`PublishedCode::count_exits`).
    pub certificate: quench_rows::residual::Certificate,
    /// The scratch registers a leave inside an inlined call fills (`BodyRunContext::scratch`): one
    /// per register of the inlined callees, the unit's past the caller's.
    pub scratch_width: usize,
    /// Whether its inlined frames' registers live in the activation's register file past the
    /// caller's (a stitched body's) and not in the scratch window its code fills: a leave inside
    /// one adopts them from the file (`Vm::adopt_window_in_lane`).
    pub framed: bool,
    pub caller_registers: u16,
    /// The frame slots past `caller_registers` the code writes in the activation's own storage (a b-jit
    /// body's scratch and inlined windows, past the environment window); 0 where it writes none there.
    pub frame_reach: usize,
    /// Whether a call's entry of it pays for itself (`LaneMethod::amortizes_entry`).
    pub amortizes: bool,
    /// The calls its code makes by callee entries, fixed at publish (`BodyCalls`).
    pub calls: BodyCalls,
    /// Whether every call of it that has run is inlined or direct: under a direct caller's native
    /// frames the lane's helper call misses (`dispatch_fast::body_call_helper`), so only such
    /// a body is called directly.
    pub closed: bool,
    /// The call records its code reads (`CallRecord`), by address: the code must not outlive them.
    pub _records: Vec<Pinned<quench_facts::call_record::CallRecord>>,
    /// The constructors its `instanceof` rows guard their operands against by identity: a collection that frees one
    /// retires it (`ProgramStore::retire_dead_native_calls`), so a word they name is never a reused one.
    pub constructors: Box<[Value]>,
    /// Whether it runs only in the realm it was compiled in: its entry proves that realm active
    /// (`Heap::Realm`) and every callee it names is that realm's, so a switch to another realm
    /// changes nothing it relies on (`ProgramStore::retire_native_calls_across_realms`).
    pub realm_bound: bool,
    /// Its entry types and its activation's result type (`TypeSummary`), where it is a
    /// whole function's body: a direct caller types the call's result with it (`DirectCallee::summary`).
    /// Read through `summary()`, which a withdrawal ends.
    pub summary: Option<TypeSummary>,
    /// Whether its entry cell has withdrawn it (`EntryCell::withdraw`): a body the cell no longer publishes
    /// types no call, so its summary is not read.
    pub withdrawn: std::cell::Cell<bool>,
}

/// The lane-body tier's per-function state (`LaneView::tier`).
pub struct LaneTier {
    /// The depth of the frameless body the prologue runs (`Vm::compile_lane_method`): its memo's typed state; the
    /// published body at that depth is the body memo's (`LaneResidual`).
    pub memo: std::cell::UnsafeCell<LaneMemo>,
    /// The residual the body runs at, held beside the memo so a call reads it without a lookup in the code memo: written
    /// where the memo installs or evicts (`LaneView::set_resident`).
    pub resident: std::cell::UnsafeCell<Option<std::rc::Rc<crate::vm::tier_machine::CodeResidual>>>,
    /// The body's state that is not its depth (`LaneBody`).
    pub tier_lane: std::cell::UnsafeCell<LaneBody>,
    /// Counts the state changes of the body (`LaneView::body_epoch`): a refused loop compile retries once it moves.
    pub body_epoch: std::cell::Cell<u32>,
    /// Every body it published, kept until the view drops: a retired body's frame leaves through `Activation::body`.
    pub pinned: std::cell::RefCell<Vec<std::rc::Rc<LaneMethod>>>,
    /// What its bodies cost and earned so far (`LaneBodyHistory`).
    pub history: std::cell::Cell<LaneBodyHistory>,
    /// What its lane bodies did, under `QUENCH_TRACE=js-jit` (`LaneBodyStats`).
    pub body_stats: LaneBodyStats,
    /// Bodies it specialized again past (`LaneView::note_lane_body_end`), whose code the
    /// direct callers that name them still run until they retire with them at a shape
    /// compaction.
    pub retired: std::cell::RefCell<Vec<std::rc::Rc<PublishedLaneMethod>>>,
    /// The views whose bodies compiled a call of this function (`LaneView::note_caller`):
    /// they specialize again when its body publishes, to call it by its entry.
    pub callers: std::cell::RefCell<Vec<*const LaneView>>,
    /// The back edges a refused loop compile left as plain jumps, as (view's first record, edge): `body_epoch` moving
    /// relinks them to their loop rows, so the site asks the compile again (`relink_refused_jumps`).
    pub refused_jumps: std::cell::RefCell<Vec<(Ip, Ip)>>,
}

/// What a lane body's code relies on beyond its guards, its direct callees' included, once
/// each. A receiver's shape is guarded at each field use (and proved again after any call,
/// `State::call_effect`, unless the VM holds it stable: `StableFacts::shapes`), so an object
/// leaving it falls out at the guard: only its slots' observations are dependencies, and a
/// compaction retires code that names shape ids (`LaneView::invalidate_shape_bindings`). A
/// holder's (prototype's) layout is read without a guard, so its departures are dependencies too.
#[derive(Default)]
pub struct LaneDependencies {
    /// The slot observations. Not a `Dep`: a slot's owner is the arena's at record time, and the record refuses an
    /// observation whose type or layout has moved on, so the observation itself is the key.
    pub slots: Vec<crate::code_dependencies::SlotDependency>,
    /// The shapes the holders' departures retire the code at (`Dep::shape`).
    pub departure_shapes: Vec<Dep>,
    /// The field cache sites whose shape sets the loads read (`NativeFieldLoad::cache`), as their owners
    /// (`Dep::owner` in `spaces::FIELD_CACHE`): a step of one retires the code.
    pub field_caches: Vec<Dep>,
    /// The direct callees' bodies, whose entries the code calls: a change of a Stable fact one of
    /// them folded retires it, and so the code that would still enter it.
    pub callees: Vec<Rc<LaneMethod>>,
}

/// The residual of a lane body at one depth, held by the body memo (`tier_machine::Codes`): the published body, and
/// what its runs left for the body its successor plans around. Its unit is the price the promotion rule reads for this
/// body (`LaneMemo::decide`).
pub struct LaneResidual {
    pub method: std::rc::Rc<PublishedLaneMethod>,
    /// The handler the prologue record had, which it takes back when the body retires.
    pub tier_prologue: *const (),
    /// Its leaves' places (`LaneLeaves`), the feedback its next body plans around.
    pub leaves_at: std::cell::Cell<LaneLeaves>,
    /// The unit the body was priced as: its IR size and what its code rests on.
    pub unit: Unit,
    /// The exit census of the body's classified residual (`LaneMethod::certificate`), which its code counts in the Jones
    /// census while the residual is installed (`PublishedCode::count_exits`).
    pub certificate: quench_rows::residual::Certificate,
}

/// A view's lane body memo: the depth the body stands at (`tier_machine`). Its residual is the program's body memo's,
/// keyed by the function and the depth (`tier_machine::Codes`), and the view holds the one it runs at (`LaneTier::resident`).
pub type LaneMemo = MemoEntry;

/// A view's lane body state that is not its depth: the depth is the view's `LaneMemo`. What remains is the entries
/// counted toward the next body (its runs, priced by `LaneMemo::decide`), and the feedback that body plans around.
pub struct LaneBody {
    /// Entries the body has taken at its current depth.
    entries: Runs,
    /// The entry count at which the body's next decision runs (`LaneView::promote`): before it, an entry only counts,
    /// as the decision cannot move the body. Zero where the next entry decides.
    next_decision_at: Runs,
    /// `recompiles` bodies before it were retired for their feedback, and `stuck` the places their leaves named, which
    /// it plans generically.
    pub recompiles: u8,
    pub stuck: LaneLeaves,
}

impl LaneBody {
    /// A body that has taken no entries, carrying `recompiles` and `stuck` on.
    pub fn fresh(recompiles: u8, stuck: LaneLeaves) -> Self {
        Self { entries: Runs::ZERO, next_decision_at: Runs::ZERO, recompiles, stuck }
    }

    #[inline]
    pub fn entries(&self) -> Runs {
        self.entries
    }

    /// A held body can only be rearmed by a lifecycle event. In particular,
    /// subtracting retired work cannot turn an unreachable gate into a finite one.
    pub fn schedule(&mut self, next: Runs, retired: Runs) {
        self.next_decision_at = if next == Runs::MAX { next } else { next - retired };
    }

    /// Whether this entry reaches a decision. A previously selected prologue
    /// may still arrive after the view released its entry.
    #[inline]
    pub fn count_entry(&mut self) -> bool {
        if self.held() {
            return false;
        }
        self.entries = self.entries + Runs::ONE;
        self.entries >= self.next_decision_at
    }

    /// Reset entry pricing without discarding call-site feedback.
    pub fn reset_entries(&mut self) {
        self.entries = Runs::ZERO;
        self.next_decision_at = Runs::ZERO;
    }

    /// Whether the cost layer holds the body at its depth: no count of entries moves its next decision
    /// (`Runs::MAX`), so its entries go uncounted until an event re-arms it (`fresh`, a demand, a loop's request).
    #[inline]
    pub fn held(&self) -> bool {
        self.next_decision_at == Runs::MAX
    }
}

/// A view's lane-body record over the run, which a lifecycle edge keeps: the bodies such
/// edges (a shape compaction, a dead native callee) dropped, and those of them no run of
/// which completed (`LaneView::drop_body`). Each dropped body doubles the next one's warm-up,
/// so a function whose bodies keep being discarded stops paying a compile for each;
/// `self.tiers.lane_body.max_lifetimes` dropped bodies, decline it.
#[derive(Clone, Copy, Default)]
pub struct LaneBodyHistory {
    pub lifetimes: u8,
    /// The bodies it specialized past because a callee published one (`respecialize_callers`).
    pub callee_recompiles: u8,
    pub late_calls: u32,
    /// Whether a compile of its body waited for its entries to pay for it (`LaneBodyOutcome::Unpaid`).
    pub unpaid: bool,
    /// Whether its body was declined for its length alone (`LaneBodyOutcome::Short`).
    pub short: bool,
    /// Whether its compile was declined, so the body stays where it is and no entry prices a compile
    /// (`LaneBodyOutcome::Declined`, `declined_compile`).
    pub declined: bool,
    /// The unit its last body was priced as, once one published: a body after a retirement is priced on it, and
    /// before the first compile on its prior (`LaneView::unit`).
    pub unit: Option<Unit>,
    /// Whether a caller's compile asked for its body (`LaneView::demand_body`).
    pub demanded: bool,
    /// Whether a loop region called it while it had no body (`LaneView::note_native_caller`).
    pub region_called: bool,
    /// The runs its retired bodies made (`EntryCell::evidence` at each retirement): entries of the
    /// function as the warm-up's are, which a recompile's pricing counts with its own warm-up's
    /// (Lindy: a function that ran this long runs on), rather than starting again from none.
    pub runs: u32,
    /// The leaves and completions at the body's last leave weighing (`LaneView::note_leave_pressure`), reset with the
    /// body's evidence at each publication.
    pub pressure: BackPressure,
    /// The completions and leaves at the body's last completion weighing (`LaneView::note_completion_pressure`), reset
    /// with the body's evidence at each publication.
    pub completed_pressure: BackPressure,
}

/// A view's lane-body report facts, which only a diagnostics run keeps
/// (`ProgramStore::js_jit_diagnostics_enabled`): its function, its compiles and the frames the
/// last inlined, and why its body declined.
#[derive(Default)]
pub struct LaneBodyStats {
    pub function: std::cell::Cell<u32>,
    pub compiles: std::cell::Cell<u32>,
    pub frames: std::cell::Cell<u32>,
    /// The last compile's inlined frames as `index:function<-parent@call-pc`, `+` marking an alternative.
    pub shape: std::cell::RefCell<String>,
    /// Wall-clock milliseconds since the epoch of each compile's publication.
    pub compiled_at: std::cell::RefCell<Vec<u64>>,
    /// Why its body declined (`decline`).
    pub declined: std::cell::Cell<&'static str>,
}

/// The frames a stack capture reads beside a lane's activations (`Vm::stack_sites_in_lane`).
pub struct LaneSites {
    /// The source pc of the lane's root frame, the innermost VM frame: its call of the outermost
    /// activation, or the deferred call where no activation is (`Vm::resume_caller_frame`,
    /// `Vm::resume_deferred_caller`). `None` for a job's run, which has no root frame: its bottom
    /// activation becomes the general loop's entry frame above the VM frames as they are.
    pub root_pc: Option<usize>,
    /// The activations outermost first, each as the frames its materialization pushes.
    pub sites: Vec<FrameSite>,
}

impl LaneMethod {
    /// Sizes this thread's scratch window for it (`BodyRunContext::scratch`): the one event that
    /// grows the window, so a run never checks it. Its publication does it
    /// (`ProgramStore::publish_lane_method`), on the thread that runs it.
    #[inline]
    pub fn reserve_scratch(&self) {
        reserve_lane_scratch(self.scratch_width);
    }

    /// Releases the capacity its vectors hold past their length, as its publication keeps them for
    /// as long as the body is published (`ProgramStore::publish_lane_method`).
    #[inline]
    pub fn trim_published(&mut self) {
        self.dependencies.trim();
        self.inlined.shrink_to_fit();
        self._records.shrink_to_fit();
    }
}

impl LaneArrayStep {
    /// The values the step keeps alive: its iteration's and the entry's environment and receiver.
    #[inline]
    pub fn roots(&self) -> impl Iterator<Item = Value> {
        self.iteration
            .values(self.element)
            .into_iter()
            .chain([self.entry.env, self.entry.this])
    }
}

impl LaneBodyStats {
    /// The report line of a view that compiled a body, `QUENCH_LANE_BODY {...}`.
    pub fn report(&self, program: usize, state: &str) -> Option<String> {
        (self.compiles.get() != 0).then(|| {
            format!(
                "QUENCH_LANE_BODY {{\"program\":{program},\"function\":{},\"compiles\":{},\"frames\":{},\"shape\":\"{}\",\"compiled_at\":{:?},\"state\":\"{state}\"}}",
                self.function.get(), self.compiles.get(), self.frames.get(), self.shape.borrow(), self.compiled_at.borrow(),
            )
        })
    }
}

impl LaneDependencies {
    /// Releases the capacity a publication's vectors hold past their length: they are built by
    /// `collect` and `dedup`, and kept for as long as the body is, its callers' too.
    #[inline]
    pub fn trim(&mut self) {
        self.slots.shrink_to_fit();
        self.departure_shapes.shrink_to_fit();
        self.callees.shrink_to_fit();
    }
}

impl Default for LaneTier {
    fn default() -> Self {
        Self {
            memo: std::cell::UnsafeCell::new(LaneMemo::start()),
            resident: std::cell::UnsafeCell::new(None),
            tier_lane: std::cell::UnsafeCell::new(LaneBody::fresh(0, LaneLeaves::NONE)),
            body_epoch: std::cell::Cell::new(0),
            refused_jumps: std::cell::RefCell::default(),
            pinned: std::cell::RefCell::default(),
            history: Default::default(),
            body_stats: LaneBodyStats::default(),
            retired: std::cell::RefCell::default(),
            callers: std::cell::RefCell::default(),
        }
    }
}

impl LaneMethod {
    /// The class of what the body rests on, the one its promotion is priced under (`DependencyClass`): a callee's
    /// identity over an object's shape over a site's feedback.
    pub fn dependency_class(&self) -> DependencyClass {
        let deps = &self.dependencies;
        if !deps.callees.is_empty() {
            DependencyClass::Callee
        } else if !deps.slots.is_empty() || !deps.departure_shapes.is_empty() || !deps.field_caches.is_empty() {
            DependencyClass::Shape
        } else {
            DependencyClass::Feedback
        }
    }

    /// The address of its compiled entry, which a direct caller calls (`DirectCallee`).
    #[inline]
    pub fn entry_address(&self) -> usize {
        self.entry as usize
    }

    /// Ends its summary, as its entry cell withdraws it (`EntryCell::withdraw`).
    #[inline]
    pub fn withdraw(&self) {
        self.withdrawn.set(true)
    }

    /// The address of its scalar entry, if it has one (`EntryCell::scalar`).
    #[inline]
    pub fn scalar_address(&self) -> Option<usize> {
        self.scalar
    }

    /// The address of its proven entry, if it has one (`EntryCell::proven_entry`).
    #[inline]
    pub fn proven_address(&self) -> Option<usize> {
        self.proven.as_ref().map(|(address, _)| *address)
    }

    /// Its row entries, if it has them (`EntryCell::rows`, `proven`, `numbers`, `uses_this`).
    #[inline]
    pub fn row_entries(&self) -> Option<RowEntries> {
        self.rows
    }
}

#[cfg(test)]
mod schedule_tests {
    use super::*;

    #[test]
    fn a_hold_survives_history_and_stale_entries_until_reset() {
        let mut body = LaneBody::fresh(2, LaneLeaves::Scattered);
        assert!(body.count_entry());
        body.schedule(Runs::MAX, Runs::measured(41));
        assert!(body.held());
        assert!(!body.count_entry());
        assert_eq!(body.entries(), Runs::ONE);
        body.reset_entries();
        assert_eq!(body.entries(), Runs::ZERO);
        assert_eq!(body.recompiles, 2);
        assert!(matches!(body.stuck, LaneLeaves::Scattered));
        assert!(!body.held());
        assert!(body.count_entry());
    }

    #[test]
    fn a_finite_gate_counts_retired_runs_exactly_once() {
        for history in 0..=7 {
            let mut body = LaneBody::fresh(0, LaneLeaves::NONE);
            body.schedule(Runs::measured(5), Runs::measured(history));
            for entry in 1..=6 {
                assert_eq!(body.count_entry(), history + entry >= 5);
            }
        }
    }
}
