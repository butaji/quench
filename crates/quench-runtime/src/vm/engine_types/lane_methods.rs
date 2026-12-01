//! Lane methods: a function's lane tier, its bodies, their history, statistics and dependencies.

use super::*;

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

pub struct LaneMethod {
    /// The slot observations and holder shapes its code relies on (`LaneDependencies`).
    pub dependencies: LaneDependencies,
    /// The Stable facts its code folded, each a dependency its publication takes.
    pub stable: StableFacts,
    /// The word its code reads at its invalidation points, set when it retires.
    pub invalidation: crate::code_dependencies::Invalidation,
    /// Its code, none for a body the system linker placed in the executable (`of_linked_base`).
    pub _code: Option<CodeMemory>,
    pub entry: BodyEntry,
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
    /// The callees it calls by their compiled entries, which its code names.
    pub direct: Box<[DirectCallee]>,
    /// Whether its code calls callees by their entries through an AOT image's call records
    /// (`DirectSite::Proven`, `AotImage::calls`), which name no `direct` callee: its runs bind the
    /// shadow frames those calls push, as a body with `direct` callees does (`Vm::stack_words_in_lane`).
    pub proven_calls: bool,
    /// Whether every call of it that has run is inlined or direct: under a direct caller's native
    /// frames the lane's helper call misses (`dispatch_fast::body_call_helper`), so only such
    /// a body is called directly.
    pub closed: bool,
    /// The call records its code reads (`CallRecord`), by address: the code must not outlive them.
    pub _records: Vec<Box<quench_bjit::call_record::CallRecord>>,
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
    /// The frameless body the prologue runs once the JavaScript tier declined the function (`Vm::compile_lane_method`).
    pub tier_lane: std::cell::UnsafeCell<LaneBody>,
    /// The warming tick (`body_tier_in_lane::warm_ticks`) of the entry its body began warming at, which a function
    /// entered rarely but for long (`LaneView::recurrent`) specializes by.
    pub warm_since: std::cell::Cell<u32>,
    /// Counts specialization attempts (`specialize_lane_body`); a refused loop compile retries once it moves.
    pub body_epoch: std::cell::Cell<u32>,
    /// (epoch, from, at): entries in `from..at` at that epoch skip the weighing (`counted_between_attempts`).
    pub weigh_at: std::cell::Cell<(u32, u32, u32)>,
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
}

/// What a lane body's code relies on beyond its guards, its direct callees' included, once
/// each. A receiver's shape is guarded at each field use (and proved again after any call,
/// `State::call_effect`, unless the VM holds it stable: `StableFacts::shapes`), so an object
/// leaving it falls out at the guard: only its slots' observations are dependencies, and a
/// compaction retires code that names shape ids (`LaneView::invalidate_shape_bindings`). A
/// holder's (prototype's) layout is read without a guard, so its departures are dependencies too.
#[derive(Default)]
pub struct LaneDependencies {
    pub slots: Vec<crate::code_dependencies::SlotDependency>,
    pub departure_shapes: Vec<u32>,
    /// The direct callees' bodies, whose entries the code calls: a change of a Stable fact one of
    /// them folded retires it, and so the code that would still enter it.
    pub callees: Vec<Rc<LaneMethod>>,
}

/// A lane view's frameless body (`LaneView::tier_lane`). Shape compaction
/// moves a body that names shape IDs back to `Unspecialized`.
pub enum LaneBody {
    /// Counting its entries toward specialization; `recompiles` bodies before it left too
    /// often for their feedback (`LaneView::note_lane_body_end`), the last of them, where
    /// `stuck`, at those few leaves only.
    Unspecialized {
        entries: u32,
        recompiles: u8,
        stuck: LaneLeaves,
    },
    /// Its body's code compiling on the code generator's thread; the function runs in the
    /// lane meanwhile, and looks for the code (`Vm::body_work_in_lane`) at entries spaced twice
    /// as far apart after each of its `looks`, up to `TIERS.lane_body.compile_poll_interval`:
    /// a function entered seldom (a hot loop's) finds its code at its next entries, and a hot
    /// one pays few looks. `wait` counts the entries left before the next.
    Compiling {
        pending: Box<dyn std::any::Any>,
        wait: std::cell::Cell<u16>,
        looks: u8,
        recompiles: u8,
        stuck: LaneLeaves,
    },
    /// The body its prologue record enters directly (`body_entry_in_lane`); `tier_prologue` is
    /// the handler that record had, which it takes back when the body retires. Its
    /// publication may retire at a lifecycle edge (`ProgramStore::retire_dead_native_calls`),
    /// which the next entry settles (`LaneView::settle_retired_body`).
    Specialized {
        method: std::rc::Rc<PublishedLaneMethod>,
        tier_prologue: *const (),
        /// Its leaves' places (`LaneLeaves`); the counts of its leaves and completed runs since
        /// it specialized live in its entry cell (`EntryCell::evidence`), toward
        /// `TIERS.lane_body.reoptimize_exits` and `TIERS.lane_body.reoptimize_share`.
        leaves_at: std::cell::Cell<LaneLeaves>,
        /// Whether a run of it completed, natively called ones included.
        completed: std::cell::Cell<bool>,
        recompiles: u8,
        /// Its predecessor's few leaves, where it left only there.
        stuck: LaneLeaves,
    },
    Declined,
}

/// A view's lane-body record over the run, which a lifecycle edge keeps: the bodies such
/// edges (a shape compaction, a dead native callee) dropped, and those of them no run of
/// which completed (`LaneView::drop_body`). Each dropped body doubles the next one's warm-up,
/// so a function whose bodies keep being discarded stops paying a compile for each;
/// `self.tiers.lane_body.max_lifetimes` dropped bodies, decline it.
#[derive(Clone, Copy, Default)]
pub struct LaneBodyHistory {
    pub lifetimes: u8,
    /// The inlining budget halvings its last plan needed to fit (`PendingLaneMethod::shrinks`).
    pub shrinks: u8,
    /// The bodies it specialized past because a callee published one (`respecialize_callers`).
    pub callee_recompiles: u8,
    pub late_calls: u32,
    /// Whether a compile of its body waited for its entries to pay for it (`LaneBodyOutcome::Unpaid`).
    pub unpaid: bool,
    /// Whether its body was declined for its length alone (`LaneBodyOutcome::Short`).
    pub short: bool,
    /// Whether a caller's compile asked for its body (`LaneView::demand_body`).
    pub demanded: bool,
    /// Whether a loop region called it while it had no body (`LaneView::note_native_caller`).
    pub region_called: bool,
    /// The planned IR instructions of its body where that body compiled quick
    /// (`tier_model::compiles_quick`), else 0: its completions weigh an optimizing compile.
    pub quick_ir: u32,
    /// Whether its next compile is the optimizing one its quick body's entries repaid
    /// (`LaneView::optimize_body`): priced already, it compiles at its next entry.
    pub optimize: bool,
    /// The runs its retired bodies made (`EntryCell::evidence` at each retirement): entries of the
    /// function as the warm-up's are, which a recompile's pricing counts with its own warm-up's
    /// (Lindy: a function that ran this long runs on), rather than starting again from none.
    pub runs: u32,
    /// Whether a u-jit body of it gave up (no run completed, or its leaves outweighed its runs) where
    /// the stencil tier also runs: the tier below serves it from then on (`tier_model::Pick::Base`), so
    /// the default mode never runs it costlier than `--b-jit` would.
    pub base_fallback: bool,
    /// Whether its current body is the b-jit body the default mode starts every function with (the tier
    /// below u-jit, by construction): its completions weigh the u-jit compile (`tier_model::promotes`).
    pub base_first: bool,
    /// Whether its b-jit body's completions repaid the u-jit compile over it: the next compile is u-jit.
    pub promoted: bool,
}

/// A view's lane-body counters, which only a diagnostics run keeps
/// (`ProgramStore::js_jit_diagnostics_enabled`): its function, its compiles and the frames the
/// last inlined, and its runs by how they ended (`LaneExit`), in that order.
#[derive(Default)]
pub struct LaneBodyStats {
    pub function: std::cell::Cell<u32>,
    pub compiles: std::cell::Cell<u32>,
    pub frames: std::cell::Cell<u32>,
    /// The last compile's inlined frames as `index:function<-parent@call-pc`, `+` marking an alternative.
    pub shape: std::cell::RefCell<String>,
    /// Wall-clock milliseconds since the epoch of each compile's publication.
    pub compiled_at: std::cell::RefCell<Vec<u64>>,
    /// Completed, left at a caller PC, inside an inlined callee, in a native call's callee,
    /// or irreversibly terminated.
    pub ends: [std::cell::Cell<u32>; super::tier_events::Event::END_COUNT],
    /// The PCs it left at, and inside inlined frames as `frame:pc`, with their counts.
    pub leaves: std::cell::RefCell<Vec<(String, u32)>>,
    /// Entries of the specialized body that ran in the lane instead (`body_admits_in_lane`).
    pub refused: std::cell::Cell<u32>,
    /// The leaves into a callee that only lacked a body while warming toward one, which count
    /// toward nothing (`dispatch_fast::leave_counts_in_lane`).
    pub warming_leaves: std::cell::Cell<u32>,
    /// Why its body declined (`decline`).
    pub declined: std::cell::Cell<&'static str>,
}

/// Where a specialized body's leaves went: at few exits, each once named, or scattered.
#[derive(Clone, Copy, PartialEq)]
pub enum LaneLeaves {
    Few([Option<LaneExit>; LANE_LEAVE_SITES]),
    Scattered,
}

/// The frames a stack capture reads beside a lane's activations (`Vm::lane_stack_sites`).
pub struct LaneSites {
    /// The source pc of the lane's root frame, the innermost VM frame: its call of the outermost
    /// activation, or the deferred call where no activation is (`Vm::resume_caller_frame`,
    /// `Vm::resume_deferred_caller`). `None` for a job's run, which has no root frame: its bottom
    /// activation becomes the general loop's entry frame above the VM frames as they are.
    pub root_pc: Option<usize>,
    /// The activations outermost first, each as the frames its materialization pushes.
    pub sites: Vec<FrameSite>,
}

impl LaneDependencies {
    /// Makes `code` retire when a fact it took changes: a slot's observation, a holder
    /// shape's departure, or one of its Stable facts or its direct callees'; `false` where a reader table is full.
    #[inline]
    pub fn subscribe(
        &self,
        stable: &StableFacts,
        code: &Rc<dyn crate::code_dependencies::DependentCode>,
        facts: &mut crate::vm::tier_queries::FactWatch<'_>,
    ) -> bool {
        self.slots
            .iter()
            .all(|dependency| facts.subscribe_slot_observation(*dependency, code))
            && self
                .departure_shapes
                .iter()
                .all(|shape| facts.subscribe_shape(*shape, code))
            && subscribe_stable(stable, code, facts)
            && self.subscribe_callees(code, facts)
    }

    /// The programs whose root constants the code folds, its own and its direct callees' and theirs
    /// in turn (`StableFacts::root_program`), each once: `ProgramStore::subscribe_root_constants`
    /// subscribes the code to them.
    pub fn root_programs(&self, stable: &StableFacts) -> Vec<crate::vm::program_store::ProgramId> {
        let mut programs: Vec<crate::vm::program_store::ProgramId> = Vec::new();
        programs.extend(stable.root_program);
        for callee in &self.callees {
            for program in callee.dependencies.root_programs(&callee.stable) {
                if !programs.contains(&program) {
                    programs.push(program);
                }
            }
        }
        programs
    }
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
    /// Runs of the body, however they ended (`ends`): the tier census's entries.
    #[inline]
    pub fn runs(&self) -> u64 {
        self.ends.iter().map(|end| u64::from(end.get())).sum()
    }

    /// The report line of a view that compiled a body, `QUENCH_LANE_BODY {...}`, with the
    /// state its body ended the run in.
    pub fn report(
        &self,
        program: usize,
        state: &str,
        op_at: &dyn Fn(u32, u32) -> Option<String>,
    ) -> Option<String> {
        (self.compiles.get() != 0).then(|| {
            let function = self.function.get();
            let [completed, at, inlined, callee, terminated] = self.ends.each_ref().map(std::cell::Cell::get);
            // A leave names the instruction it left at, in the function it left in. Places are
            // generated compile, line and PC numbers and opcode names, never guest text.
            let leaves = self.leaves.borrow().iter().map(|(at, count)| {
                let place = match at.split_once('#') {
                    Some((place, site)) => {
                        let op = site.split_once('@').and_then(|(function, pc)| op_at(function.parse().ok()?, pc.parse().ok()?));
                        format!("{place} f{site} {}", op.unwrap_or_default())
                    }
                    None => at.clone(),
                };
                format!("[\"{place}\",{count}]")
            }).collect::<Vec<_>>().join(",");
            format!(
                "QUENCH_LANE_BODY {{\"program\":{program},\"function\":{function},\"compiles\":{},\"frames\":{},\"shape\":\"{}\",\"compiled_at\":{:?},\"state\":\"{state}\",\"refused\":{},\"completed\":{completed},\"left_at\":{at},\"left_inlined\":{inlined},\"left_in_callee\":{callee},\"terminated\":{terminated},\"leaves\":[{leaves}]}}",
                self.compiles.get(), self.frames.get(), self.shape.borrow(), self.compiled_at.borrow(), self.refused.get(),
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

    /// Subscribes `code` to the Stable facts of its direct callees' bodies, and theirs in turn.
    #[inline]
    pub fn subscribe_callees(
        &self,
        code: &Rc<dyn crate::code_dependencies::DependentCode>,
        facts: &mut crate::vm::tier_queries::FactWatch<'_>,
    ) -> bool {
        self.callees.iter().all(|callee| {
            subscribe_stable(&callee.stable, code, facts)
                && callee.dependencies.subscribe_callees(code, facts)
        })
    }
}

impl Default for LaneTier {
    fn default() -> Self {
        Self {
            tier_lane: std::cell::UnsafeCell::new(LaneBody::Unspecialized {
                entries: 0,
                recompiles: 0,
                stuck: LaneLeaves::NONE,
            }),
            warm_since: std::cell::Cell::new(0),
            body_epoch: std::cell::Cell::new(0),
            weigh_at: std::cell::Cell::new((0, 0, 0)),
            pinned: std::cell::RefCell::default(),
            history: Default::default(),
            body_stats: LaneBodyStats::default(),
            retired: std::cell::RefCell::default(),
            callers: std::cell::RefCell::default(),
        }
    }
}

impl LaneBody {
    /// Its place in the per-function tier machine (`tier_machine`).
    #[inline]
    pub fn tier_state(&self) -> TierState {
        match self {
            Self::Unspecialized { .. } => TierState::Warming,
            Self::Compiling { .. } => TierState::Compiling,
            Self::Specialized { .. } if crate::jit_mode::quick_only() => TierState::QJit,
            Self::Specialized { .. } => TierState::UJit,
            Self::Declined => TierState::Declined,
        }
    }
}

impl LaneLeaves {
    pub const NONE: Self = Self::Few([None; LANE_LEAVE_SITES]);

    /// These and `other`'s exits together.
    #[inline]
    pub fn union(self, other: Self) -> Self {
        other.exits().fold(self, Self::with)
    }
}

impl LaneLeaves {
    #[inline]

    pub fn with(self, exit: LaneExit) -> Self {
        let Self::Few(mut exits) = self else {
            return self;
        };
        if exits.contains(&Some(exit)) {
            return self;
        }
        match exits.iter_mut().find(|slot| slot.is_none()) {
            Some(slot) => {
                *slot = Some(exit);
                Self::Few(exits)
            }
            None => Self::Scattered,
        }
    }

    /// The exits these name: none where scattered.
    #[inline]
    pub fn exits(&self) -> impl Iterator<Item = LaneExit> + '_ {
        let exits: &[_] = match self {
            Self::Few(exits) => exits,
            Self::Scattered => &[],
        };
        exits.iter().flatten().copied()
    }
}

impl LaneMethod {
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
