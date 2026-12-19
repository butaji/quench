//! A loop site's compilations (`LoopSite::tier`): its current code, the compile under way on
//! the code generator's thread, the element views it assumes, and the values earlier code
//! found were no `i32`.

use super::*;
use crate::compiled::loop_model;
use crate::compiled::{ElementViews, LoopEntry, LoopRegion};
use quench_runtime::vm::engine_types::{LoopMemo, LoopPending, LoopResidual};
use quench_runtime::vm::memo_entry::{Decided, Promotion};
use quench_runtime::vm::tier_machine::Codes;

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
    pub(crate) fn weigh_run(&mut self, backedges: u64, early: bool) {
        self.runs = self.runs.saturating_add(1);
        self.iterations = self.iterations.saturating_add(backedges);
        if early {
            self.early_exits = self.early_exits.saturating_add(1);
        }
    }

    /// A failed binding widens the next projection to live reads. The
    /// ordinary pressure controller still decides whether to recompile.
    /// A missing stub conveys no information about the backing.
    pub(crate) fn missed_entry(&mut self, codes: &mut Codes, site: &LoopSite, exit: crate::compiled::LaneExit) {
        if matches!(exit, crate::compiled::LaneExit::Entry) {
            self.views = None;
        }
        self.retire_code(codes, site.code_id());
    }

    /// A callee its code calls by the helper got a body after it compiled (`record_late_call`): the
    /// code goes where a compilation remains, and the next one calls the callee by its entry.
    pub(crate) fn late_callee(&mut self, codes: &mut Codes, site: &LoopSite) -> bool {
        let retires = self.compilations < site.tiers.loops.max_compilations && self.code().is_some();
        if retires {
            self.retire_code(codes, site.code_id());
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

    /// The native runs of its code so far.
    pub(crate) fn runs(&self) -> u64 {
        u64::from(self.runs)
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
    pub(crate) fn select(&mut self, codes: &mut Codes, site: &LoopSite, views: ElementViews) -> bool {
        // Live reads have no entry representation to invalidate.
        let Some(current) = self.views else { return true };
        let common = current.common(views);
        if common == Some(current) {
            return true;
        }
        if self.compilations >= site.tiers.loops.max_compilations {
            return false;
        }
        self.views = Some(common.unwrap_or(views));
        self.retire_code(codes, site.code_id());
        true
    }

    /// Whether the site has native code or may still compile it. A site whose compilations
    /// ran out, or under a policy that compiles no loop regions, takes its backward jump in
    /// the interpreter without reading an entry: reading one at every iteration had cost
    /// V8-v7 Crypto `--jit` a third of its instructions under memory-first.
    pub(crate) fn may_run(&self, tiers: &Tiers, policy: quench_runtime::MemoryPolicy) -> bool {
        let full = quench_runtime::jit_mode::process().allows(quench_rows::depth::Depth::Full);
        self.is_published()
            || (!(full && self.full_declined)
                && self.compilations < tiers.loops.max_compilations
                && crate::compiled::loop_tier_compiles(policy))
    }

    /// Effective cap for this loop; never downgrades `Depth::Full` runs to `b-jit` stencils.
    pub(crate) fn effective_cap(&self) -> quench_rows::depth_state::CapFor {
        quench_rows::depth_state::CapFor::of(quench_runtime::jit_mode::process())
    }

    /// Whether this entry passes to the interpreter's jump while the code compiles: entries
    /// between looks count down, and a look publishes code that is ready.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn awaits_code(&mut self, vm: &mut Vm, site: &LoopSite) -> bool {
        // A site with published code keeps running it while a higher depth compiles.
        let published = self.is_published();
        let Some(work) = self.memo.work_mut() else {
            return false;
        };
        if work.wait > 0 {
            work.wait -= 1;
            return !published;
        }
        self.poll_pending(vm, site) && !published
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
            Ok(OsrCompile::Done(region)) => self.publish(vm, promotion, site, *region),
            Ok(OsrCompile::Stale) => self.memo = promotion.abandon(),
            Ok(OsrCompile::Failed(why)) => self.fail_compile(promotion, why, site),
        }
        false
    }

    fn fail_compile(&mut self, promotion: Promotion, why: crate::compiled::Refusal, site: &LoopSite) {
        crate::compiled::base_region::note_refusal(why);
        let full = promotion.full_from().is_some();
        self.memo = promotion.abandon();
        if full {
            self.full_declined = true;
        } else {
            self.retire_compiles(site);
        }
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
        match started {
            Ok(pending) => {
                let (mut facts, programs) = vm.fact_watch();
                if pending.watch(&mut facts, programs) {
                    let pending = Box::new(pending) as Box<dyn std::any::Any>;
                    self.memo = promotion.begin(LoopPending { pending, wait: 0 });
                } else {
                    self.memo = promotion.abandon();
                }
            }
            Err(why) => self.fail_compile(promotion, why, site),
        }
        self.awaits_code(vm, site);
    }

    /// Moves the memo by the loop's cost decision after its entries (`loop_model::decide_at`), and returns the compile it
    /// decided, which the caller begins (`start`) or gives up. Installed code that its dependencies retired is
    /// withdrawn first, so a compile decided from there starts at zero facts.
    pub(crate) fn decide(&mut self, codes: &mut Codes, site: &LoopSite, seen: loop_model::Warmup) -> Option<Promotion> {
        if self.code().is_some_and(|code| !code.is_published()) {
            self.retire_code(codes, site.code_id());
        }
        let cap = self.effective_cap();
        let memo = std::mem::replace(&mut self.memo, LoopMemo::start());
        let history = match self.mean_trip() {
            Some(trip) => loop_model::LoopHistory::Native { entries: self.entries(), trip },
            None if quench_runtime::jit_mode::process().allows(quench_rows::depth::Depth::Full)
                && seen.taken >= 32 =>
            {
                loop_model::LoopHistory::Native {
                    entries: 1_000_000_000,
                    trip: u64::from(seen.taken).max(16),
                }
            }
            None => loop_model::LoopHistory::Backedges(seen),
        };
        match loop_model::decide_at(site.tiers, memo, site.span(), history, cap) {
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

    /// Ends the site's compiles, as a declined or failed region does: later entries build no entry
    /// record. A promoted site keeps entering the stencil code it has.
    fn retire_compiles(&mut self, site: &LoopSite) {
        self.compilations = site.tiers.loops.max_compilations;
        if !self.is_published() {
            site.entering.set(false);
        }
    }

    /// Publishes `region` while the facts its code names hold (`ProgramStore::publish_region`), at the depth `promotion`
    /// decided (`loop_model::install_at`).
    fn publish(&mut self, vm: &mut Vm, promotion: Promotion, site: &LoopSite, region: crate::compiled::CompiledOsrRegion) {
        let certificate = region.certificate;
        let cap = quench_rows::depth_state::CapFor::of(quench_runtime::jit_mode::process());
        let code: LoopResidual = {
            let (mut facts, programs) = vm.fact_watch();
            programs.publish_region(region, &mut facts)
        };
        match loop_model::install_at(
            vm.programs.codes_mut(),
            promotion,
            site.owner(),
            site.header,
            code,
            certificate,
            cap,
        ) {
            Ok((memo, resident)) => {
                self.memo = memo;
                self.resident = Some(resident);
            }
            Err(promotion) => self.memo = promotion.abandon(),
        }
    }
}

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
pub(crate) fn defers_to_enclosing(site: &LoopSite, frame: quench_runtime::vm::engine_types::Registers) -> bool {
    if site.warm_backedge(frame) {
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
