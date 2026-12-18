//! Loop regions: loop sites, the regions compiled from them and the loop tier.

use super::*;
use crate::vm::back_pressure::BackPressure;
use quench_rows::cost::Runs;
use crate::vm::memo_entry::MemoEntry;

/// The row a loop site's header record holds. Written only through `rewrite::loop_header` and
/// `rewrite::loop_header_take`; read through `get`.
pub struct HeaderRow(std::cell::Cell<LaneRow>);

impl HeaderRow {
    pub fn new(row: LaneRow) -> Self {
        Self(std::cell::Cell::new(row))
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn get(&self) -> LaneRow {
        self.0.get()
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn set(&self, row: LaneRow) {
        self.0.set(row);
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn replace(&self, row: LaneRow) -> LaneRow {
        self.0.replace(row)
    }
}

/// The two rows a loop's backward jump record runs: its opcode's plain backward jump row, and the row that holds
/// the record's loop site (`LaneInstruction::loop_site`), which takes the jump's own step and then the site's turn.
#[derive(Clone, Copy)]
pub struct LoopRows {
    pub plain: LaneRow,
    pub site: LaneRow,
    /// What the jump commits before it selects its successor: where a leave at its taken edge resumes.
    pub effect: crate::staged::JumpEffect,
}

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
    /// The loop's header and backward jump PCs.
    pub header: u32,
    pub backedge: u32,
    pub jump: isize,
    /// The backward jump record's rows (`LoopRows`): the site's while it holds the record, the plain one once it retires.
    pub rows: LoopRows,
    /// The header record's own handler while the site holds that record
    /// (`loop_header_miss`), which enters the loop's native code wherever control arrives at
    /// the header; `LaneRow::NONE` otherwise.
    pub header_row: HeaderRow,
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
    /// The runs of the loop the warm-up's backward jumps came in, one per activation (`run_frame`) that took them.
    pub runs: std::cell::Cell<u32>,
    /// The registers of the activation whose run the warm-up counts now.
    pub run_frame: std::cell::Cell<usize>,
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
    /// The thresholds its VM's tier controllers read.
    pub tiers: &'static Tiers,
    pub tier: std::cell::RefCell<LoopTier>,
    /// The function's lane body planned to start at this loop's header (`run_loop_body`).
    pub body: std::cell::RefCell<LoopBody>,
    /// The header dispatches that found the body idle (`plan_loop_body`), each an iteration
    /// of the interpreter's or a region's entry, and the iterations the loop takes before its
    /// body is planned again (`loop_model::body_taken`, at the size its last plan had).
    pub body_seen: std::cell::Cell<u64>,
    /// The header dispatches an idle body still waits for before its plan (`LoopSite::body_waits`).
    pub body_wait: std::cell::Cell<quench_rows::cost::Runs>,
    /// Whether a call boundary no region runs made the loop a body's (`loop_body::offer_body`).
    pub body_offered: std::cell::Cell<bool>,
    /// Whether an enclosing admitted loop still enters (`LoopSite::inside_admitted_loop`); false once none does.
    pub enclosed: std::cell::Cell<bool>,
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
    Idle,
    Ready {
        method: std::rc::Rc<PublishedLaneMethod>,
    },
    Declined,
}

/// The published code of a loop region: the residual a loop's memo installs.
pub type LoopResidual = Rc<crate::code_dependencies::PublishedCode<CompiledOsrRegion>>;

/// A loop region's compile under way: its handle, and the entries left before the next look for its code
/// (`Tiers::lane_body`'s `compile_poll_interval`). It is the work its memo's `Compiling` state holds.
pub struct LoopPending {
    pub pending: Box<dyn std::any::Any>,
    pub wait: u16,
}

/// A loop's memo: no code (`Zero`), a compile decided and in flight (`Compiling`, under its `LoopPending`), or the
/// region's code installed (`Stencil`). A loop's region runs at stencil depth only, so no full residual exists. The
/// code the memo's stencil stands for is the site's (`LoopTier::resident`).
pub type LoopMemo = MemoEntry<LoopPending>;

/// A loop site's compilations: its memo (`LoopMemo`, which holds the compile under way), the element views both assume
/// (those the latest entry found), and the values earlier code found were no `i32`, which the next compilation holds as `f64`s.
pub struct LoopTier { // AUDIT(TOD-2542 #64) open work order (do it, then delete this comment; never delete it unfixed): fold this struct into LoopSite's variants.
    /// None after an entry contract failed. The next residual then
    /// resolves each access from the frame, regardless of representation.
    pub views: Option<ElementViews>,
    pub memo: LoopMemo,
    /// The installed region's residual in the code memo (`tier_machine::Codes`), held beside the memo: the memo writes
    /// it where it installs or evicts the code, and it is set exactly where the memo stands at stencil depth.
    pub resident: Option<std::rc::Rc<crate::vm::tier_machine::CodeResidual>>,
    pub compilations: u32,
    /// Native runs of the region and the iterations they took: the loop's mean trip count.
    pub runs: u32,
    pub iterations: u64,
    /// Entries the guards declined: each paid for the entry's guards and ran no iteration.
    pub declined: u32,
    /// The entries and iterations at the site's last weighing (`LoopSite::settle`): the next one is due once the
    /// entries double, and weighs the runs since this one.
    pub pressure: BackPressure,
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

impl LoopTier {
    /// Iterations per native run, or `None` before the first run.
    pub fn mean_trip(&self) -> Option<u64> {
        self.iterations.checked_div(u64::from(self.runs))
    }
}

impl LoopSite {
    /// The bytecodes of one iteration, from the header to the backward jump.
    pub fn span(&self) -> u64 {
        u64::from(self.backedge - self.header + 1)
    }

    /// Repeated warm-up activations establish the loop's trips before native runs do.
    pub fn warmup_trips(&self) -> Option<Runs> {
        let runs = u64::from(self.runs.get());
        (runs > 1).then(|| Runs::measured(u64::from(self.taken.get()) / runs))
    }

    /// Expected iterations per entry for a function's initial tier decision: repeated native runs
    /// if measured, then repeated warm-up activations, else the tier prior (`ASSUMED_LOOP_TRIP`).
    pub fn prior_body_trips(&self) -> Runs {
        let tier = self.tier.borrow();
        if tier.runs > 1
            && let Some(mean) = tier.mean_trip()
        {
            return Runs::measured(mean);
        }
        drop(tier);
        self.warmup_trips()
            .unwrap_or(Runs::measured(crate::vm::tier_policy::ASSUMED_LOOP_TRIP))
    }

    /// A first region run can begin partway through an activation. Only repeated
    /// samples establish the loop work attributable to one whole body entry.
    pub fn body_trips(&self) -> Runs {
        let tier = self.tier.borrow();
        if tier.runs > 1 {
            return body_trips(Runs::measured(u64::from(tier.runs)), tier.mean_trip());
        }
        drop(tier);
        self.warmup_trips().unwrap_or_else(|| {
            let tier = self.tier.borrow();
            body_trips(Runs::measured(u64::from(tier.runs)), tier.mean_trip())
        })
    }

    /// The admitted region of this loop, as the memo of `specializations` holds it (`region_at`).
    #[inline]
    pub fn region_in(&self, specializations: &crate::vm::specializations::Specializations) -> Option<std::rc::Rc<LoopRegion>> {
        specializations.region_at(self.function, self.header)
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
    /// The function whose lane view owns this loop: the owner its code's memo entry rests on (`Codes::insert`).
    #[inline]
    pub fn owner(&self) -> quench_rows::FunctionId {
        quench_rows::FunctionId::from_raw(self.function)
    }

    /// The code memo's key of this loop's region (`tier_machine::loop_id`).
    #[inline]
    pub fn code_id(&self) -> crate::vm::tier_machine::CodeId {
        crate::vm::tier_machine::loop_id(self.owner(), self.header)
    }

    /// Whether the model has admitted the compile.
    #[inline]
    pub fn is_hot(&self) -> bool {
        self.taken.get() > self.needed.get()
    }
}

impl LoopTier {
    /// A loop with no code, no compile under way and no counts.
    pub fn start() -> Self {
        Self {
            views: Some(ElementViews::default()),
            memo: LoopMemo::start(),
            resident: None,
            compilations: 0,
            runs: 0,
            iterations: 0,
            declined: 0,
            pressure: BackPressure::default(),
        }
    }

    /// The installed code, published or not.
    pub fn code(&self) -> Option<&LoopResidual> {
        self.resident.as_deref().and_then(crate::vm::tier_machine::CodeResidual::loop_code)
    }

    /// Retires the installed code through the code memo, if any (`Codes::remove`): the memo leaves at zero facts and the
    /// cell withdraws. The code retires for the runs already inside it to finish.
    pub fn retire_code(&mut self, codes: &mut crate::vm::tier_machine::Codes, id: crate::vm::tier_machine::CodeId) {
        if let Some(code) = codes.remove(&id) {
            code.retire();
        }
        self.evicted();
    }

    /// The memo evicted this loop's code (`LaneView::retire_body`), which the caller has retired: the memo leaves at
    /// zero facts and the cell withdraws.
    pub fn evicted(&mut self) {
        let memo = std::mem::replace(&mut self.memo, LoopMemo::start());
        self.memo = match memo.retire() {
            Ok((_, memo)) => memo,
            Err(memo) => memo,
        };
        self.resident = None;
    }

    #[inline]
    pub fn is_published(&self) -> bool {
        self.code().is_some_and(|code| code.is_published())
    }
}

fn body_trips(samples: Runs, mean: Option<u64>) -> Runs {
    match mean {
        Some(trips) if samples > Runs::ONE => Runs::measured(trips),
        _ => Runs::ONE,
    }
}

#[cfg(test)]
mod trip_tests {
    use super::*;

    #[test]
    fn one_partial_region_run_does_not_establish_body_work() {
        assert_eq!(body_trips(Runs::ZERO, None), Runs::ONE);
        assert_eq!(body_trips(Runs::ONE, Some(120)), Runs::ONE);
        assert_eq!(body_trips(Runs::measured(2), Some(6)), Runs::measured(6));
        assert_eq!(body_trips(Runs::measured(2), Some(0)), Runs::ZERO);
    }
}
