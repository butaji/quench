//! A loop site's compilations (`LoopSite::tier`): its current code, the compile under way on
//! the code generator's thread, the element views it assumes, and the values earlier code
//! found were no `i32`.

use super::*;
use crate::compiled::loop_model;
use crate::compiled::{ElementViews, LoopEntry, LoopRegion};
use quench_runtime::vm::engine_types::{LoopMemo, LoopPending, LoopResidual};
use quench_runtime::vm::memo_entry::{Decided, Promotion};

#[path = "loop_tier/arrays.rs"]
mod arrays;
pub(crate) use arrays::*;

#[path = "loop_tier/compile_policy.rs"]
mod compile_policy;
pub(crate) use compile_policy::*;

#[path = "loop_tier/native_loads.rs"]
mod native_loads;
pub(crate) use native_loads::*;

#[path = "loop_tier/region_inputs.rs"]
mod region_inputs;
pub(crate) use region_inputs::*;

pub(crate) use quench_runtime::vm::engine_types::LoopTier;

#[quench_macros::ext(LoopTierOps1)]
impl LoopTier {
    /// Weighs a run that took `backedges` backward edges: its iterations join the loop's measured trips, which
    /// the entry economics weigh (`LoopSite::settle`).
    pub(crate) fn weigh_run(&mut self, backedges: u64) {
        self.runs = self.runs.saturating_add(1);
        self.iterations = self.iterations.saturating_add(backedges);
    }

    /// Handles an entry the published code's guards missed at run time: a fact the code rests on changed, so the
    /// code retires through its dependency and no residual is published for the site until it compiles again
    /// (`resumable` finds none). Where the loop's measured trips repay an entry (`loop_model::trip_repays_entry`),
    /// the next compilation versions no loop bound on entry, once. The miss itself is weighed as a decline.
    pub(crate) fn missed_entry(&mut self, tiers: &Tiers, span: u64) {
        let trip = self.mean_trip().unwrap_or(0);
        if !self.unbounded
            && self.compilations < tiers.loops.max_compilations
            && loop_model::trip_repays_entry(tiers, span, trip)
        {
            self.unbounded = true;
        }
        self.retire_code();
    }

    /// A callee its code calls by the helper got a body after it compiled (`record_late_call`): the
    /// code goes where a compilation remains, and the next one calls the callee by its entry.
    pub(crate) fn late_callee(&mut self, tiers: &Tiers) -> bool {
        let retires = self.compilations < tiers.loops.max_compilations && self.code().is_some();
        if retires {
            self.retire_code();
        }
        retires
    }

    pub(crate) fn weigh_declines(&mut self, declines: u32) {
        self.declined = self.declined.saturating_add(declines);
    }

    /// The entries made, native runs and declined ones, and the iterations the runs took.
    pub(crate) fn entries(&self) -> u64 {
        u64::from(self.runs) + u64::from(self.declined)
    }

    pub(crate) fn iterations(&self) -> u64 {
        self.iterations
    }

    /// Iterations per native run, or `None` before the first run.
    /// The native runs of its code so far.
    pub(crate) fn runs(&self) -> u64 {
        u64::from(self.runs)
    }

    pub(crate) fn mean_trip(&self) -> Option<u64> {
        self.iterations.checked_div(u64::from(self.runs))
    }

    /// Whether published code can re-enter `region` at `pc` (`CompiledOsrRegion::can_run_from`).
    pub(crate) fn resumable(&self, region: &LoopRegion, pc: u32) -> bool {
        self.code()
            .and_then(|code| code.lease())
            .is_some_and(|code| code.can_run_from(region, pc))
    }

    /// Whether code over the element `views` an entry found may run: typed code of no kind runs
    /// over any typed kind; code over any other views goes where a compilation remains, which the
    /// entry then makes over these, or over no kind where two kinds were found.
    pub(crate) fn select(&mut self, tiers: &Tiers, views: ElementViews) -> bool {
        let common = self.views.common(views);
        if common == Some(self.views) {
            return true;
        }
        if self.compilations >= tiers.loops.max_compilations {
            return false;
        }
        self.views = common.unwrap_or(views);
        self.retire_code();
        true
    }

    /// Whether the site has native code or may still compile it. A site whose compilations
    /// ran out, or under a policy that compiles no loop regions, takes its backward jump in
    /// the interpreter without reading an entry: reading one at every iteration had cost
    /// V8-v7 Crypto `--jit` a third of its instructions under memory-first.
    pub(crate) fn may_run(&self, tiers: &Tiers, policy: quench_runtime::MemoryPolicy) -> bool {
        self.is_published()
            || (self.compilations < tiers.loops.max_compilations
                && crate::compiled::loop_tier_compiles(policy))
    }

    /// Whether this entry passes to the interpreter's jump while the code compiles: entries
    /// between looks count down, and a look publishes code that is ready.
    #[inline(always)]
    pub(crate) fn awaits_code(&mut self, vm: &mut Vm, site: &LoopSite) -> bool {
        // A site with published code, or none under way, has nothing to wait for. A look still
        // counting down is one decrement here; only the look itself leaves the inline path.
        let Some(work) = self.memo.work_mut() else {
            return false;
        };
        if work.wait > 0 {
            work.wait -= 1;
            return true;
        }
        self.poll_pending(vm, site)
    }

    /// The entries left before the next look, which the caller runs untried (`LoopSite::skips_entry`):
    /// the next entry looks.
    pub(crate) fn take_wait(&mut self) -> u32 {
        self.memo
            .work_mut()
            .map_or(0, |work| u32::from(std::mem::take(&mut work.wait)))
    }

    #[cold]
    fn poll_pending(&mut self, vm: &mut Vm, site: &LoopSite) -> bool {
        let memo = std::mem::replace(&mut self.memo, LoopMemo::start());
        let (LoopPending { pending, .. }, promotion) = match memo.detach() {
            Ok(split) => split,
            Err(memo) => {
                self.memo = memo;
                return false;
            }
        };
        use crate::compiled::OsrCompile;
        match crate::compiled::pending_osr(pending).poll(vm) {
            Err(pending) => {
                let wait = site.tiers.lane_body.compile_poll_interval;
                self.memo = promotion.begin(LoopPending { pending, wait });
                return true;
            }
            Ok(OsrCompile::Done(region)) => self.publish(vm, promotion, *region),
            Ok(OsrCompile::Stale) => self.memo = promotion.abandon(),
            Ok(OsrCompile::Failed(why)) => {
                crate::compiled::base_region::note_refusal(why);
                self.memo = promotion.abandon();
                self.retire_compiles(site);
            }
        }
        if site.diagnostics && self.is_published() {
            site.counters
                .compile_successes
                .set(site.counters.compile_successes.get().saturating_add(1));
        }
        false
    }

    /// Begins the compile `promotion` decided, with `started` its region's compile: the memo is `Compiling` under the
    /// handle while the facts its code names hold, and gives the promotion up otherwise. Looks for the code at once.
    fn start(
        &mut self,
        promotion: Promotion,
        started: Result<crate::compiled::PendingOsrRegion, crate::compiled::Refusal>,
        vm: &mut Vm,
        site: &LoopSite,
    ) {
        let watched = match started {
            Ok(pending) => {
                let (mut facts, programs) = vm.fact_watch();
                pending.watch(&mut facts, programs).then(|| Box::new(pending) as Box<dyn std::any::Any>)
            }
            Err(why) => {
                crate::compiled::base_region::note_refusal(why);
                None
            }
        };
        match watched {
            Some(pending) => self.memo = promotion.begin(LoopPending { pending, wait: 0 }),
            None => {
                self.memo = promotion.abandon();
                self.retire_compiles(site);
            }
        }
        self.awaits_code(vm, site);
    }

    /// Moves the memo by the loop's cost decision after its entries (`loop_model::decide`), and returns the compile it
    /// decided, which the caller begins (`start`) or gives up. Installed code that its dependencies retired is
    /// withdrawn first, so a compile decided from there starts at zero facts.
    pub(crate) fn decide(&mut self, site: &LoopSite) -> Option<Promotion> {
        if self.code().is_some_and(|code| !code.is_published()) {
            self.retire_code();
        }
        let memo = std::mem::replace(&mut self.memo, LoopMemo::start());
        match loop_model::decide(site.tiers, memo, site.span(), self.entries(), self.mean_trip()) {
            Decided::Settled(memo) => {
                self.memo = memo;
                None
            }
            Decided::Compile(promotion) => Some(promotion),
        }
    }

    /// Refuses the loop's compiles: its memo's cost fact says they never pay (`MemoEntry::refuse`).
    pub(crate) fn refuse(&mut self) {
        let memo = std::mem::replace(&mut self.memo, LoopMemo::start());
        self.memo = memo.refuse();
    }

    /// Retires the installed code, if any, through its dependency; the memo leaves at zero facts (`MemoEntry::retire`).
    fn retire_code(&mut self) {
        let memo = std::mem::replace(&mut self.memo, LoopMemo::start());
        self.memo = match memo.retire() {
            Ok((_, memo)) => memo,
            Err(memo) => memo,
        };
        if let Some(code) = self.resident.take() {
            code.retire();
        }
    }

    /// Ends the site's compiles, as a declined or failed region does: later entries build no entry
    /// record. A promoted site keeps entering the stencil code it has.
    fn retire_compiles(&mut self, site: &LoopSite) {
        self.compilations = site.tiers.loops.max_compilations;
        if !self.is_published() {
            site.entering.set(false);
        }
    }

    /// Publishes `region` while the facts its code names hold (`ProgramStore::publish_region`), as the stencil the
    /// compile `promotion` decided (`loop_model::install`), with the region's exit certificate.
    fn publish(&mut self, vm: &mut Vm, promotion: Promotion, region: crate::compiled::CompiledOsrRegion) {
        let certificate = region.certificate;
        let code: LoopResidual = {
            let (mut facts, programs) = vm.fact_watch();
            programs.publish_region(region, &mut facts)
        };
        match loop_model::install(promotion, &code, certificate) {
            Ok(memo) => {
                self.memo = memo;
                self.resident = Some(code);
            }
            Err(promotion) => {
                code.retire();
                self.memo = promotion.abandon();
            }
        }
    }
}

#[path = "loop_tier/field_reads.rs"]
mod field_reads;

/// The plain region of `site`'s loop, which leaves at each method call the inliner declined
/// (`MethodCalls::Exit`).
#[inline(never)]
pub(crate) fn method_call_region_in_lane(
    cx: *mut LaneContext,
    site: &LoopSite,
) -> Option<LoopRegion> {
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let (function_index, function, decoded) = loop_function_in_lane(cx, code)?;
    // The lane run owns the VM here.
    let machine = unsafe { vm(cx) };
    let natives = inline_native_calls(machine, code, function_index, &decoded);
    crate::compiled::analyze_osr_region_detailed(
        function,
        &decoded,
        machine.programs.constants(unsafe { (*cx).program }),
        &code.field_sites,
        code.shared_register_root_masks(function_index),
        site.header,
        site.backedge,
        crate::compiled::MethodCalls::Exit,
        &|pc| natives.contains(pc),
    )
    .ok()
}

/// The instructions a loop's region runs in place rather than leaving at: a native method the loop
/// holds inline is run by the lane (`intrinsic_call`), so its call is no exit of the region
/// (`native_method_call`), and so is a member of a Stable global read by name (`Math.abs`,
/// `Vm::native_callees`).
fn inline_native_calls(
    machine: &mut Vm,
    code: &ResidualProgram,
    function_index: u32,
    decoded: &[WideInstruction],
) -> quench_runtime::bitset::BitSet {
    let members = machine.native_callees(code, function_index, decoded);
    quench_runtime::bitset::BitSet::from_fn(decoded.len(), |pc| {
        crate::compiled::native_method_call(machine, decoded, pc)
            || members[pc].is_some_and(|(_, native, _)| {
                crate::compiled::inlines_in_loop_call(
                    native,
                    quench_runtime::bytecode::ImmediateLayout::argument_count(decoded[pc].imm()),
                )
            })
    })
}

/// Whether `site`, inside an admitted loop (`LoopSite::inside_admitted_loop`), leaves the region to it: while
/// it warms up, counting its back edges as `interprets` does, and from then on only once an enclosing
/// loop has warmed up too. A hot inner loop whose outer loop runs too few iterations to warm (a
/// function called once) takes its own region instead of running as plain jumps for good.
pub(crate) fn defers_to_enclosing(site: &LoopSite) -> bool {
    if site.warm_backedge() {
        return true;
    }
    site.enclosing.get().is_some_and(|enclosing| {
        enclosing.iter().any(|outer| {
            // SAFETY: as `inside_admitted_loop`: the sites are boxed with the lane view that runs.
            let outer = unsafe { &**outer };
            outer.is_admitted() && outer.enters() && outer.taken.get() >= outer.needed.get()
        })
    })
}
