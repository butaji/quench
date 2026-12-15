//! Lane views: a function's compiled lane records, their tiers, hints and retirement.

use super::*;
use crate::vm::tier_machine::{CodeKey, CodeResidual, Codes};

/// A function's lane view: one record per instruction, and the one register
/// its direct memory accesses go through. Accesses through any other
/// register, and lane instructions other than the binding load that would
/// write this one, take the general path, so the memory view tracks the
/// register exactly.
pub struct LaneView {
    /// A record's handler may change while the lane runs (`requicken`); its other fields do not.
    pub records: SpecializedRegion,
    /// Per instruction, whether the general loop enters the lane there: the
    /// straight-line lane run from it is long enough to repay the lane's
    /// entry cost, and its record does not read the accumulator. Kept apart
    /// from the records, which only the lane reads.
    pub entries: Box<[u64]>,
    /// The thresholds its VM's tier controllers read, as the VM held them when the view was derived.
    pub tiers: &'static Tiers,
    /// The depth cap of the run the view was derived under, resolved once from the process's `DepthCap`
    /// (`CapFor::of`): every promotion of the view's bodies is decided and installed under it.
    pub cap: quench_rows::depth_state::CapFor,
    /// The function the view derives: the function half of its bodies' and loops' keys in the code memo (`tier_machine::CodeKey`).
    pub function: quench_rows::FunctionId,
    pub memory_register: Option<u16>,
    /// How a lane call activates the function without a frame; `None`
    /// when its activation needs a frame (locals outside registers).
    pub activation: Option<ActivationShape>,
    /// Whether its records may read a field through the activation's `this` (a `this` site), so a
    /// row of it may trust `this` (`dispatch_fast::note_lane_this`); conservative.
    pub this_rows: bool,
    /// The facts of its body a frameless call target records (`TargetBody`), found on its
    /// first resolution: every closure of the function shares them.
    pub target_body: std::cell::OnceCell<TargetBody>,
    pub _string_case_filters: Box<[StringCaseFilter]>,
    /// The window of an environment activation, when its local and closure records also run
    /// in one (`specialize_environment_window`).
    pub environment_window: Option<EnvironmentWindow>,
    /// Whether the straight-line lane run from the function's first instruction reaches its
    /// `Return` (`entry_run_returns`): a call from a native runs it whole in the lane
    /// (`Vm::run_frame_from_lane`), whatever the run's length, since that call enters no
    /// general loop the lane would save.
    pub returns_from_entry: bool,
    /// The loops whose backward jumps run `loop_jump_row` (`loop_jump_miss` on a miss). The view owns them for the
    /// records that point into them, which are their only readers.
    pub loops: Box<[LoopSite]>,
    /// The backward jumps' PCs, ascending, each with the index in `loops` of the first loop
    /// it closes: a leave finds its loop by a binary search over the few loops, where a table
    /// over every instruction cost 4 bytes per instruction of every view.
    pub loop_at_backedge: Box<[(u32, u32)]>,
    /// The vector regions whose first records point into them (`vector_region`): only
    /// those records read them.
    #[cfg_attr(not(test), allow(dead_code))]
    pub vector_regions: Box<[VectorRegion]>,
    /// The record an activation starts at (`LaneView::start`): its first, or `prologue`
    /// while the JavaScript tier may claim the function (`LaneView::claim_for_tier`).
    pub start: std::cell::Cell<Ip>,
    /// The tier prologue (the tier prologue row (`PrologueFrame::tier_prologue`)), outside the records so the function's PCs
    /// stay its records'; written when the tier may claim the function.
    pub prologue: std::cell::UnsafeCell<LaneInstruction>,
    /// The lane-body tier's state of this function (`LaneTier`), made when the tier first
    /// looks at it: a view the tier never touches (every view under `--no-jit`, most views
    /// otherwise) keeps one word instead of about 540 bytes.
    pub tier: std::cell::OnceCell<Box<LaneTier>>,
    /// What native callers read to enter its body (`EntryCell`); the one entry word
    /// of the function, published and withdrawn with its body.
    pub entry: EntryCell,
    /// Per record, the register whose value it reads as the carried accumulator
    /// (`NO_ACCUMULATOR` where it reads none): a lane body that leaves at it resumes
    /// with that register carried, as falling through from its producer would.
    pub accumulator_registers: Box<[u16]>,
    pub plain_backward_jump_sites: usize,
    /// The `GetField`, `SetField` and `LoadCapture` records past its sites' loop headers, whose own-field hints a shape compaction clears.
    pub field_records: Box<[u32]>,
    /// The by-name records past its sites' loop headers, whose global-object hints (`name_row`, `global_name_store`) a shape
    /// compaction clears, and a change of the global lexical names they answer past (`LaneView::clear_name_hints`).
    pub name_records: Box<[u32]>,
    /// The operator records whose proven form reads a register whose int32 fact is Stable (`BindingTime::Stable`), each with that proven handler and its
    /// checked form: what `retire_int_speculation` restores once an update overflowed one.
    pub int_speculating: Box<[(u32, LaneRow, LaneRow)]>,
    /// Each allocating record's forms by pc, the collector's first (`allocation_forms::form_index`), which
    /// `Vm::retire_placements` re-forms the record from.
    pub allocations: Box<[(u32, [LaneRow; crate::vm::allocation_forms::ALLOCATION_FORMS])]>,
    /// The proof each allocating record's placement names, by pc ascending: the view's own minted copy, made at
    /// derivation and re-made at each publication (`reform_allocations`). A pc absent here is the collector's arena.
    pub placements: std::cell::UnsafeCell<Box<[(u32, crate::staged::lifetime::Placed)]>>,
    /// The registers its records read as `Speculative` int32s (`int_steps::native_handed_doubles`).
    pub speculative_registers: Box<[u16]>,
    /// The dependents of the field records whose target hints read through a prototype, by pc (`record_hint`): the
    /// view owns them, so each lives as long as the records it resets.
    pub record_hints: std::cell::RefCell<std::collections::HashMap<u32, std::rc::Rc<RecordHint>>>,
    /// The arms of the polymorphic records (`bake_arm`): each a receiver layout and the prototype's answer for it. A
    /// record's mode names its span. A bump table: a record's arms are appended when it bakes them, and the table is
    /// cleared once no record is baked, so the spans a reset record abandons are reclaimed then.
    pub baked_arms: std::cell::RefCell<Vec<(u32, u64)>>,
    /// The keyed body published beside the generic one, for the argument facts its callers prove (`publish_keyed`).
    pub keyed: std::cell::RefCell<Option<Box<KeyedBody>>>,
    /// The keyed bodies it replaced, kept until the view drops: direct callers run their code until they re-plan.
    pub keyed_retired: std::cell::RefCell<Vec<Box<KeyedBody>>>,
    /// The callers' demands for keyed bodies of this view (`demand_keyed`), served at its next specialization.
    pub keyed_demands: std::cell::RefCell<Vec<KeyedDemand>>,
    /// The keyed direct callees its bodies call, boxed so their descriptors hold, kept as the bodies they belong to.
    pub keyed_calls: std::cell::RefCell<Vec<Box<DirectCallee>>>,
    /// The records whose answer is baked into the record (`bake_hint`), by pc, with the row each takes once that
    /// answer retires: the record's hint dependency resets it (`reset_field_hint`), so its held row reads no table.
    pub baked_hints: std::cell::RefCell<std::collections::HashMap<u32, LaneRow>>,
}

/// A record's hint, as a dependent of the fact its row rests on: the registry retires it when that fact breaks. A
/// field record's hint (`Dep::prototype`) retires to a generic hint (`rewrite::field_hint`); an element store's retires
/// to the row it had before the fact (`retired`).
pub struct RecordHint {
    /// The view that owns this hint, which is live while the hint's code is (`LaneView::record_hint`).
    view: *const LaneView,
    pc: u32,
    /// The row a retirement gives the record; `None` for a field record, whose hint resets to generic.
    retired: Option<LaneRow>,
    reader: std::cell::Cell<u64>,
}

impl crate::code_dependencies::DependentCode for RecordHint {
    /// Published while its view holds it: the view drops it with the records it resets.
    fn is_published(&self) -> bool {
        true
    }
    fn retire(&self) {
        // SAFETY: the view owns this hint, and the table reaches the hint only through a strong count
        // (`Weak::upgrade`), so the view is live.
        let view = unsafe { &*self.view };
        match self.retired {
            None => crate::vm::rewrite::field_hint(view, self.pc, crate::vm::rewrite::Rule::Retire),
            // SAFETY: as `field_hint`: the view owns the hint, so its first record is live with the record.
            Some(row) => unsafe {
                let ip = view.records().add(self.pc as usize);
                crate::vm::rewrite::live(view.records(), ip, row, crate::vm::rewrite::Rule::Retire);
            },
        }
    }
    fn reader_id(&self) -> &std::cell::Cell<u64> {
        &self.reader
    }
}

impl LaneView {
    /// The dependent of the field record at `pc`, made at its first target hint and kept by the view.
    pub fn record_hint(&self, pc: u32) -> std::rc::Rc<RecordHint> {
        self.record_hints.borrow_mut().entry(pc).or_insert_with(|| {
            std::rc::Rc::new(RecordHint { view: std::ptr::from_ref(self), pc, retired: None, reader: Default::default() })
        }).clone()
    }

    /// The dependent of the record at `pc` that rests on the facts its row bakes (an ordinary-elements fact of its array,
    /// `space::INTEGRITY`, or the prototype facts a read memo rests on): retiring one returns the record to `retired`,
    /// the row it had before the fact, such as its protocol row, its builtin call row or its full call row.
    pub fn retiring_hint(&self, pc: u32, retired: LaneRow) -> std::rc::Rc<RecordHint> {
        self.record_hints.borrow_mut().entry(pc).or_insert_with(|| {
            std::rc::Rc::new(RecordHint { view: std::ptr::from_ref(self), pc, retired: Some(retired), reader: Default::default() })
        }).clone()
    }

    /// The proof of the allocation at `pc` of the view's function, `None` where it has none (the collector's arena).
    ///
    /// # Safety
    /// No `reform_allocations` runs while the reference is held: a publication runs at a lane exit, where no lane run
    /// holds the view's proofs.
    #[inline]
    pub unsafe fn placed_at(&self, pc: u32) -> Option<&crate::staged::lifetime::Placed> {
        // SAFETY: as the caller promises.
        let table = unsafe { &*self.placements.get() };
        table.binary_search_by_key(&pc, |entry| entry.0).ok().map(|index| &table[index].1)
    }

    /// Points the entry back at its tier prologue (`tier_prologue`): the specialized body it ran
    /// retires, a rewrite of the runtime's own.
    ///
    /// # Safety
    /// As `claim_for_tier`: no lane body or handler of this entry runs.
    pub unsafe fn restore_prologue(&self, tier_prologue: *const ()) {
        // SAFETY: the function's contract.
        unsafe { crate::vm::rewrite::detached(&mut *self.prologue.get(), tier_prologue, crate::vm::rewrite::Rule::Retire) };
    }

    /// Admits every record as a lane entry: a body compiled ahead (`AheadImages`) leaves at any record it does not
    /// make, and the lane takes the record on there (`ExecutionMode::NativeOnly` has nothing else to run it with). The
    /// derived set keeps only the records a straight-line run from a jump target repays, which an image body need not be.
    pub fn admit_every_record(&mut self) {
        self.entries.fill(u64::MAX);
    }

    /// Its lane-body tier state, made on first use.
    #[inline]
    pub fn tier(&self) -> &LaneTier {
        match self.tier.get() {
            Some(tier) => &**tier,
            None => self.make_tier(),
        }
    }

    /// Makes the view's lane-body tier state (`tier`'s first use), off the hot path.
    #[cold]
    #[inline(never)]
    fn make_tier(&self) -> &LaneTier {
        self.tier.get_or_init(Box::default)
    }

    /// The installed residual of its body, if one is installed: the published body and its runs. The view holds it
    /// beside its memo (`LaneTier::resident`), so the hot path reads it without a lookup in the body memo.
    #[inline]
    pub fn installed(&self) -> Option<&LaneResidual> {
        // SAFETY: the cell is written only where the memo installs or evicts (`set_resident`), which runs no lane body
        // while a borrow of it is held.
        unsafe { &*self.tier().resident.get() }.as_deref().and_then(CodeResidual::body)
    }

    /// Holds `residual` as the body the view runs at, which the memo's transition named (`tier_machine::resident`).
    pub fn set_resident(&self, residual: Option<std::rc::Rc<CodeResidual>>) {
        // SAFETY: as `installed`; a transition runs no lane body.
        unsafe { *self.tier().resident.get() = residual };
        // The threshold the decision was made for belonged to the body it held before: the next entry decides again.
        // SAFETY: as above; the lane body's counts are written here only at a transition.
        unsafe { (*self.tier().tier_lane.get()).next_decision_at = 0 };
    }

    /// Repoints the view after the code memo evicted its body residual at `depth` (`tier_machine::evicted`). The evicted
    /// body's exits leave the census, and its code stays alive for the direct callers still running it (`retired`).
    pub fn body_evicted(&self, codes: &Codes, depth: quench_rows::depth::Depth, residual: std::rc::Rc<CodeResidual>) {
        if let Some(body) = residual.body() {
            body.method.release_exits();
            self.tier().retired.borrow_mut().push(body.method.clone());
        }
        // SAFETY: as `lane_body`; the eviction runs no lane body.
        let memo = unsafe { &mut *self.tier().memo.get() };
        let lower = super::tier_machine::evicted(memo, codes, &self.entry, self.function, depth);
        self.set_resident(lower);
    }

    /// The memo evicted the loop region of the loop headed at `header`: that loop's memo falls to zero facts and its
    /// cell withdraws (`LoopTier::evicted`).
    fn loop_evicted(&self, header: u32) {
        if let Some(site) = self.loops.iter().find(|site| site.header == header) {
            site.tier.borrow_mut().evicted();
        }
    }

    /// Retires every code of the view's function the code memo holds (`Codes::retire`): its bodies and its loop regions.
    /// Each code retires with it; a body's view repoints to the one below (`body_evicted`) and a loop's withdraws
    /// (`loop_evicted`). The installed body's bookkeeping is that of `drop_body`.
    pub fn retire_body(&self, codes: &mut Codes) {
        if let Some(leaves_at) = self.installed().map(|live| live.leaves_at.get()) {
            self.book_dropped_body(leaves_at);
        }
        for ((code, depth), residual) in codes.retire(self.function) {
            residual.retire();
            match code {
                CodeKey::Body(_) => self.body_evicted(codes, depth, residual),
                CodeKey::Loop(_, header) => self.loop_evicted(header),
            }
        }
    }

    /// The name of its body's state, for the diagnostics report (`LaneBodyStats::report`).
    #[inline]
    pub fn body_state_in_lane(&self) -> &'static str {
        if self.installed().is_some() {
            "specialized"
        } else if self.tier().history.get().declined {
            "declined"
        } else {
            "unspecialized"
        }
    }

    /// Its body's state, the entries it counted, and whether the tier claimed its prologue and
    /// is still warming, for the diagnostics report of a view that never compiled
    /// (`QUENCH_LANE_STATE`).
    #[inline]
    pub fn body_detail_in_lane(&self) -> (&'static str, Option<u32>, bool, bool) {
        let entries = self.warming().then(|| {
            // SAFETY: as `lane_body`; read only.
            let body = unsafe { &*self.tier().tier_lane.get() };
            u32::try_from(body.entries).unwrap_or(u32::MAX)
        });
        (
            self.body_state_in_lane(),
            entries,
            self.start.get() == self.prologue.get().cast_const(),
            self.warming(),
        )
    }

    /// Clears the global-object hints of its by-name loads and stores: a global
    /// lexical name was declared (`Vm::note_global_lexical_names`).
    #[inline]
    pub fn clear_name_hints(&self) {
        self.clear_hints(&self.name_records);
    }

    /// Resets the hint of the record at `pc` to generic, if it is a field access or by-name record
    /// (`rewrite::field_hint`): the site's fact it rested on retired. A by-name record's hint is a
    /// global-object hint, which `set_field_hint` publishes as well.
    #[inline]
    pub(in crate::vm) fn reset_field_hint(&self, pc: u32) {
        if self.field_records.contains(&pc) || self.name_records.contains(&pc) {
            self.clear_hints(&[pc]);
        }
        let unheld = self.baked_hints.borrow_mut().remove(&pc);
        if let Some(unheld) = unheld {
            if self.baked_hints.borrow().is_empty() {
                self.baked_arms.borrow_mut().clear();
            }
            crate::vm::rewrite::region(&self.records, pc as usize, unheld, crate::vm::rewrite::Rule::Retire);
        }
    }

    /// Records that the answer of the field record at `pc` is baked into it, which retires with its hint: the record
    /// takes `unheld` once `reset_field_hint` resets the hint.
    pub fn bake_hint(&self, pc: u32, unheld: LaneRow) {
        self.baked_hints.borrow_mut().insert(pc, unheld);
    }

    /// Gives every operator record that reads a speculative int32 register its checked form
    /// (`int_kinds`): an update overflowed such a register, so it may hold a double from now on.
    /// A record whose handler changed since (`operator_row` widened it) already runs a checked one;
    /// a loop header's handler is held by its site.
    pub(in crate::vm) fn retire_int_speculation(&self) {
        use crate::vm::rewrite::{self, Rule};
        for &(pc, proven, checked) in &self.int_speculating {
            if self.records.kind(pc as usize) == proven.kind() {
                rewrite::region(&self.records, pc as usize, checked, Rule::Retire);
            }
            for site in &self.loops {
                if site.header == pc && site.header_row.get().kind() == proven.kind() {
                    rewrite::loop_header(site, checked, Rule::Retire);
                }
            }
        }
    }

    /// Gives every record whose row `map` names another that one, the loop headers' held
    /// rows too: a retired speculation's rows take their checked forms.
    pub(in crate::vm) fn rewrite_rows(
        &self,
        map: &impl Fn(RowKind) -> Option<LaneRow>,
        rule: crate::vm::rewrite::Rule,
    ) {
        use crate::vm::rewrite;
        for pc in 0..self.records.len() {
            if let Some(checked) = map(self.records.kind(pc)) {
                rewrite::region(&self.records, pc, checked, rule);
            }
        }
        for site in &self.loops {
            if let Some(checked) = map(site.header_row.get().kind()) {
                rewrite::loop_header(site, checked, rule);
            }
        }
    }

    /// Starts activations at the first record again, once the tier declines the function.
    #[inline]
    pub fn release_from_tier(&self) {
        self.start.set(self.records());
    }

    /// OSR tier coverage and outcomes, for opt-in JIT diagnostics.
    pub fn osr_diagnostics(&self, specializations: &crate::vm::specializations::Specializations) -> OsrDiagnostics {
        let mut sites: Vec<OsrSiteDiagnostics> =
            self.loops.iter().map(|site| osr_site_diagnostics(site, specializations)).collect();
        sites.sort_unstable_by_key(|site| (site.header_pc, site.backedge_pc));
        OsrDiagnostics {
            plain_backward_jump_sites: self.plain_backward_jump_sites,
            admitted_sites: self.loops.iter().filter(|site| site.is_admitted()).count(),
            promotion_only_sites: self.loops.iter().filter(|site| site.promotion_only).count(),
            currently_compiled_sites: self
                .loops
                .iter()
                .filter(|site| site.tier.borrow().is_published())
                .count(),
            runs: self.loop_total(|site| site.tier.borrow().runs as u64),
            declines: std::array::from_fn(|index| {
                self.loop_total(|site| site.declines[index].get())
            }),
            sites,
        }
    }

    /// The sum of `count` over every loop site.
    fn loop_total<T: std::iter::Sum>(&self, count: impl Fn(&LoopSite) -> T) -> T {
        self.loops.iter().map(count).sum()
    }
}

/// One loop site's OSR diagnostics: its region, status, and run facts.
fn osr_site_diagnostics(
    site: &LoopSite,
    specializations: &crate::vm::specializations::Specializations,
) -> OsrSiteDiagnostics {
    let call_boundary_pcs = site.region_in(specializations).map_or_else(
        || site.call_boundary_pcs.to_vec(),
        |region| region.call_boundary_pcs(),
    );
    let deferred_call = !call_boundary_pcs.is_empty();
    let tier = site.tier.borrow();
    OsrSiteDiagnostics {
        header_pc: site.header,
        backedge_pc: site.backedge,
        status: if site.promotion_only {
            OsrSiteStatus::PromotionOnly
        } else if site
            .analysis_failure
            .is_some_and(|failure| failure.is_call_boundary())
        {
            OsrSiteStatus::CallBoundary
        } else if site.analysis_failure.is_some() {
            OsrSiteStatus::Rejected
        } else {
            OsrSiteStatus::Admitted
        },
        failure: site.analysis_failure,
        call_boundary_pcs,
        admitted: site.is_admitted(),
        deferred_call,
        tier_threshold_reached: site.is_hot(),
        iterations: tier.iterations,
        runs: tier.runs as u64,
        analysis_rejection: site.analysis_failure.map(|failure| failure.reason),
        declines: std::array::from_fn(|index| site.declines[index].get()),
    }
}

impl LaneView {
    /// Whether it has no body installed and counts entries toward one, its first or a next.
    #[inline]
    pub fn warming(&self) -> bool {
        self.installed().is_none() && !self.tier().history.get().declined
    }

    #[inline]
    pub fn clear_hints(&self, pcs: &[u32]) {
        for &pc in pcs {
            let record = std::cell::UnsafeCell::raw_get(&self.records[pc as usize]);
            // SAFETY: each listed record's operand is `field`, and it is no loop's header
            // (`holds_field_hint`); its handler reads the hint whole, between runs that write it.
            unsafe {
                (*record).operand.field.shape = crate::vm::NO_FIELD_RECEIVER;
                (*record).call_link.set(NO_CALL_LINK);
            }
        }
    }

    #[inline]
    pub fn records(&self) -> Ip {
        self.records.base()
    }
}

impl LaneView {
    /// Withdraws the installed body (`tier_machine::withdraw`), which the view keeps (`retired`) for the direct callers
    /// still running it. Its entries restart at zero; `declined` marks a body retired for a refused compile.
    pub fn withdraw_installed(&self, codes: &mut Codes, declined: bool) {
        // SAFETY: as `lane_body`; no lane body runs while the memo transitions.
        let memo = unsafe { &mut *self.tier().memo.get() };
        let residual = super::tier_machine::withdraw(memo, codes, &self.entry, self.function);
        self.set_resident(super::tier_machine::resident(memo, codes, self.function));
        // SAFETY: as `lane_body`.
        unsafe { (*self.tier().tier_lane.get()).entries = 0 };
        let history = self.tier().history.get();
        let body = residual.as_ref().and_then(|residual| residual.body());
        self.tier().history.set(LaneBodyHistory {
            declined,
            unit: body.map(|body| body.unit).or(history.unit),
            ..history
        });
        if let Some(body) = body {
            self.tier().retired.borrow_mut().push(body.method.clone());
        }
    }

    /// Whether a body compiled a call of this function (`note_caller`): native callers want its
    /// body whatever its length, which only the lane's own entries ask to amortize.
    #[inline]
    pub fn called_by_bodies(&self) -> bool {
        !self.tier().callers.borrow().is_empty() || self.tier().history.get().demanded
    }

    /// A body that went at a lifecycle edge warms again from the start, keeping where it and its predecessors left,
    /// and its recompiles, as its successor's feedback: a call site's behavior outlives the shape ids the edge
    /// renumbered. One no run of which completed counts as wasted (`LaneBodyHistory`).
    pub fn drop_body(&self, codes: &mut Codes) {
        let Some(leaves_at) = self.installed().map(|live| live.leaves_at.get()) else {
            return;
        };
        self.book_dropped_body(leaves_at);
        self.withdraw_installed(codes, false);
    }

    /// The bookkeeping of a body that goes at a lifecycle edge: its runs are credited, its lifetime counted, and the
    /// places its leaves went join its successor's feedback (`leaves_at`).
    fn book_dropped_body(&self, leaves_at: LaneLeaves) {
        self.credit_runs();
        let history = self.tier().history.get();
        self.tier().history.set(LaneBodyHistory {
            lifetimes: history.lifetimes.saturating_add(1),
            ..history
        });
        // SAFETY: as `lane_body`; the body's leaves join its successor's feedback.
        let body = unsafe { &mut *self.tier().tier_lane.get() };
        body.stuck = body.stuck.union(leaves_at);
    }
}

impl LaneView {
    /// Books its current body's runs to its history (`LaneBodyHistory::runs`) as the body goes.
    #[inline]
    pub fn credit_runs(&self) {
        let (completions, leaves) = self.entry.evidence();
        let history = self.tier().history.get();
        let runs = u32::try_from(completions.saturating_add(leaves)).unwrap_or(u32::MAX);
        self.tier().history.set(LaneBodyHistory {
            runs: history.runs.saturating_add(runs),
            ..history
        });
    }
}
