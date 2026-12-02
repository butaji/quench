//! A loop site's compilations (`LoopSite::tier`): its current code, the compile under way on
//! the code generator's thread, the element views it assumes, and the values earlier code
//! found were no `i32`.

use super::*;
use crate::compiled::{ElementViews, LoopEntry, LoopRegion};
#[allow(unused_imports)]
use crate::ext_traits::*;

#[path = "loop_tier/arrays.rs"]
mod arrays;
pub(crate) use arrays::*;

#[path = "loop_tier/compile_policy.rs"]
mod compile_policy;
pub(crate) use compile_policy::*;

pub(crate) use quench_runtime::vm::engine_types::LoopTier;

#[quench_macros::ext(LoopTierOps1)]
impl LoopTier {
    /// Weighs a run that took `backedges` backward edges; `left` where it left inside the loop rather than at its
    /// exit. Runs that each leave before their first backward edge, `widen_after_leaves` in a row, pay their entry
    /// for nothing: the code goes and the site compiles no more, so its backward jump stays the interpreter's.
    /// A run that keeps the code may move it to u-jit (`promote`).
    pub(crate) fn weigh_run(&mut self, tiers: &Tiers, backedges: u64, left: bool) {
        self.runs = self.runs.saturating_add(1);
        // A run does not clear `entry_misses`: a site whose published code misses its entry guard and then
        // runs another way (the interpreter or a lower tier) would otherwise reset the count on every outer
        // iteration and never widen (v_array_push_grow: a fresh array each outer trip, ~2,350 Ir per miss).
        self.iterations = self.iterations.saturating_add(backedges);
        self.fruitless = if left && backedges == 0 {
            self.fruitless.saturating_add(1)
        } else {
            0
        };
        self.tier_runs = self.tier_runs.saturating_add(1);
        self.tier_left = self.tier_left.saturating_add(u32::from(left));
        self.demote_if_worse(tiers);
        if self.fruitless >= tiers.loops.widen_after_leaves {
            self.compilations = tiers.loops.max_compilations;
            if let Some(code) = self.code.take() {
                code.retire();
            }
        }
        self.promote(tiers);
    }

    /// Measured: the u-jit region leaves more often than the b-jit region it replaced (`demotes`), so
    /// each of its runs pays more exits than its code saves. The site goes back to b-jit for good.
    fn demote_if_worse(&mut self, tiers: &Tiers) {
        if self.demotes(tiers) {
            self.demote();
        }
    }

    /// The site goes back to its b-jit region for good: the current code retires.
    fn demote(&mut self) {
        self.demoted = true;
        self.base = true;
        self.promote_at = None;
        if let Some(code) = self.code.take() {
            code.retire();
        }
    }

    /// The run share that left inside the loop, per mille, of the current code's runs.
    fn left_permille(&self) -> u32 {
        (u64::from(self.tier_left) * quench_runtime::vm::tier_policy::PER_MILLE
            / u64::from(self.tier_runs.max(1))) as u32
    }

    /// Whether the u-jit region a promotion published has left more often than the b-jit region it
    /// replaced (`base_left_permille`), over a window of `loops.warmup_taken` runs, where a compilation remains.
    fn demotes(&self, tiers: &Tiers) -> bool {
        let Some(base) = self.base_left_permille else {
            return false;
        };
        !self.base
            && !self.demoted
            && self.compilations < tiers.loops.max_compilations
            && self.tier_runs >= tiers.loops.warmup_taken
            && self.left_permille() > base
    }

    /// Moves a b-jit region the default mode picked to u-jit once the loop's iterations reach
    /// `promote_at` (`loop_model::promotion_taken`): the stencil code goes, and the next entry compiles
    /// the u-jit region, where a compilation remains.
    pub(crate) fn promote(&mut self, tiers: &Tiers) {
        let due = self.promote_at.is_some_and(|at| self.iterations >= at);
        if !self.base || self.compilations >= tiers.loops.max_compilations || !due {
            return;
        }
        // The stencil code keeps running while the u-jit region compiles (`promoting`): the
        // entry that finds it ready publishes it in the stencil code's place.
        self.base = false;
        self.promoting = true;
    }

    /// The backward edges a run of the current code may take before it leaves to move to u-jit
    /// (`LoopEntry::set_backedge_budget`): for a b-jit region the default mode picked, the
    /// iterations left until the u-jit region is ahead of it; none otherwise.
    pub(crate) fn backedge_budget(&self, tiers: &Tiers) -> Option<u64> {
        if !self.base || self.compilations >= tiers.loops.max_compilations {
            return None;
        }
        self.promote_at.map(|at| at.saturating_sub(self.iterations))
    }

    /// Whether the u-jit region of a promoted site is still to start compiling.
    pub(crate) fn promotion_due(&self) -> bool {
        self.promoting && self.pending.is_none()
    }

    /// Counts an entry the published code's guards declined: past `widen_after_leaves` over the code's life,
    /// the code goes and the next compilation versions no loop bound on entry, once.
    pub(crate) fn missed_entry(&mut self, tiers: &Tiers) {
        if self.unbounded || self.compilations >= tiers.loops.max_compilations {
            return;
        }
        self.entry_misses += 1;
        if self.entry_misses < tiers.loops.widen_after_leaves {
            return;
        }
        self.unbounded = true;
        if let Some(code) = self.code.take() {
            code.retire();
        }
    }

    /// A callee its code calls by the helper got a body after it compiled (`record_late_call`): the
    /// code goes where a compilation remains, and the next one calls the callee by its entry.
    pub(crate) fn late_callee(&mut self, tiers: &Tiers) -> bool {
        let retires = self.compilations < tiers.loops.max_compilations && self.code.is_some();
        if retires && let Some(code) = self.code.take() {
            code.retire();
        }
        retires
    }

    pub(crate) fn weigh_declines(&mut self, tiers: &Tiers, declines: u32) {
        self.declined = self.declined.saturating_add(declines);
        self.tier_declined = self.tier_declined.saturating_add(declines);
        // A u-jit region whose every entry declined, over the window a promoted one is measured on,
        // ran nothing its code was for: the site takes the b-jit region (richards' schedule loop
        // declined each entry of its u-jit region and ran interpreted from then on).
        if !self.base
            && !self.demoted
            && !self.stencil_declined
            && self.tier_runs == 0
            && self.tier_declined >= tiers.loops.warmup_taken
            && self.compilations < tiers.loops.max_compilations
        {
            self.demote();
        }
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
        self.code
            .as_ref()
            .and_then(|code| code.lease())
            .is_some_and(|code| code.can_run_from(region, pc))
    }

    /// Makes the compile under way stale where its code names shape ids, which a shape
    /// compaction renumbers.
    pub(crate) fn retire_named_shapes(&self) {
        if let Some(pending) = &self.pending {
            crate::compiled::pending_osr_ref(&**pending).retire_named_shapes();
        }
    }

    /// Counts a run of the code that left at `pc`. An operation or element read left `widen_after_leaves`
    /// times joins the widened ones and the code goes, where a compilation remains: the next
    /// entry compiles the loop holding that operation's result as a double.
    pub(crate) fn left_at(&mut self, tiers: &Tiers, pc: usize, read: bool) {
        let widened = self.widened.binary_search(&pc).is_ok();
        if !(read || !widened)
            || self.abandoned.binary_search(&pc).is_ok()
            || self.compilations >= tiers.loops.max_compilations
        {
            return;
        }
        let at = self
            .leaves
            .iter()
            .position(|(left, _)| *left == pc)
            .unwrap_or_else(|| {
                self.leaves.push((pc, 0));
                self.leaves.len() - 1
            });
        self.leaves[at].1 += 1;
        if self.leaves[at].1 < tiers.loops.widen_after_leaves {
            return;
        }
        self.leaves.swap_remove(at);
        let list = if widened {
            &mut self.abandoned
        } else {
            &mut self.widened
        };
        list.push(pc);
        list.sort_unstable();
        if let Some(code) = self.code.take() {
            code.retire();
        }
    }

    /// Counts a run that left at the field store at `pc`, whose in-place arms missed
    /// (`Lowering::store_leaves`). The first time it has left `widen_after_leaves` times the code
    /// goes and the next compilation plans the store again from what its cache learned since
    /// (a store the loop had not run yet had no plan); after that it widens as `left_at` does.
    pub(crate) fn left_store(&mut self, tiers: &Tiers, pc: usize) {
        if self.refed.binary_search(&pc).is_ok() {
            return self.left_at(tiers, pc, false);
        }
        if self.compilations >= tiers.loops.max_compilations {
            return;
        }
        let at = self
            .leaves
            .iter()
            .position(|(left, _)| *left == pc)
            .unwrap_or_else(|| {
                self.leaves.push((pc, 0));
                self.leaves.len() - 1
            });
        self.leaves[at].1 += 1;
        if self.leaves[at].1 < tiers.loops.widen_after_leaves {
            return;
        }
        self.leaves.swap_remove(at);
        self.refed.push(pc);
        self.refed.sort_unstable();
        if let Some(code) = self.code.take() {
            code.retire();
        }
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
        if let Some(code) = self.code.take() {
            code.retire();
        }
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
        if self.pending.is_none() {
            return false;
        }
        if self.wait > 0 {
            self.wait -= 1;
            return true;
        }
        self.poll_pending(vm, site)
    }

    /// The entries left before the next look, which the caller runs untried (`LoopSite::skips_entry`):
    /// the next entry looks.
    pub(crate) fn take_wait(&mut self) -> u32 {
        u32::from(std::mem::take(&mut self.wait))
    }

    #[cold]
    fn poll_pending(&mut self, vm: &mut Vm, site: &LoopSite) -> bool {
        let Some(pending) = self.pending.take() else {
            return false;
        };
        if self.wait > 0 {
            self.wait -= 1;
            self.pending = Some(pending);
            return true;
        }
        use crate::compiled::OsrCompile;
        let program = vm.programs.get(vm.active_program);
        match crate::compiled::pending_osr(pending).poll(vm, program.as_deref()) {
            Err(pending) => {
                self.wait = site.tiers.lane_body.compile_poll_interval;
                self.pending = Some(pending);
                return true;
            }
            Ok(OsrCompile::Done(region)) => self.publish(vm, region),
            Ok(OsrCompile::Stale) => {}
            Ok(OsrCompile::Failed) => {
                // A region that lowered no code (it is lowered off the loop's thread) or whose
                // code failed retires the site, as one declined at the start does.
                self.compilations = site.tiers.loops.max_compilations;
                self.promoting = false;
                if !self.is_published() {
                    site.entering.set(false);
                }
            }
        }
        if site.diagnostics && self.is_published() {
            site.compile_successes
                .set(site.compile_successes.get().saturating_add(1));
        }
        false
    }

    /// Holds the compile `started`, while the facts its code names hold, and looks for its
    /// code at once.
    fn start(
        &mut self,
        started: Option<crate::compiled::PendingOsrRegion>,
        vm: &mut Vm,
        site: &LoopSite,
    ) {
        self.pending = started
            .filter(|pending| {
                let (mut facts, programs) = vm.fact_watch();
                pending.watch(&mut facts, programs)
            })
            .map(|pending| Box::new(pending) as Box<dyn std::any::Any>);
        self.wait = 0;
        if self.pending.is_none() {
            self.compilations = site.tiers.loops.max_compilations;
            self.promoting = false;
            // A declined or failed region retires the site now: later entries build no entry
            // record. A promoted site keeps entering the stencil code it has.
            if !self.is_published() {
                site.entering.set(false);
            }
        }
        self.awaits_code(vm, site);
    }

    /// Publishes `region` while the facts its code names hold (`ProgramStore::publish_region`).
    fn publish(&mut self, vm: &mut Vm, region: crate::compiled::CompiledOsrRegion) {
        // A promoted site's stencil code goes as the u-jit region takes its place.
        if let Some(replaced) = self.code.take() {
            replaced.retire();
        }
        // The b-jit region's measured exits, which the u-jit region taking its place is held to (`demotes`).
        if self.promoting {
            self.base_left_permille = Some(self.left_permille());
        }
        (self.tier_runs, self.tier_left, self.tier_declined) = (0, 0, 0);
        self.promoting = false;
        self.code = Some({
            let (mut facts, programs) = vm.fact_watch();
            programs.publish_region(region, &mut facts)
        });
    }
}

/// The calls of `function` that a BaseJIT region of it may inline: the callees its call sites
/// reached, which the lane would activate in place (`direct_callees_in_lane`).
fn region_calls(
    cx: *mut LaneContext,
    machine: &mut Vm,
    program: &ResidualProgram,
    function: u32,
) -> crate::compiled::RegionCalls {
    // SAFETY: the program's views outlive the lane run.
    let own = unsafe { &*(*cx).views }
        .get(function as usize)
        .and_then(quench_runtime::vm::program_store::derived_lane_view);
    let (Some(own), Some(body)) = (own, program.function_get(function as usize)) else {
        return Default::default();
    };
    let candidates = direct_callees_in_lane(machine, own, function, program, body);
    machine.region_calls(program, function, own, &candidates)
}

/// The calls of `function` a Cranelift region of it calls by their entries: the callees its call
/// sites reached, whose bodies are then in demand (`bind_callees`), as a lane body's are.
fn unit_region_calls(
    cx: *mut LaneContext,
    machine: &mut Vm,
    program: &ResidualProgram,
    function: u32,
) -> crate::compiled::RegionCalls {
    // SAFETY: the program's views outlive the lane run.
    let own = unsafe { &*(*cx).views }
        .get(function as usize)
        .and_then(quench_runtime::vm::program_store::derived_lane_view);
    let (Some(own), Some(body)) = (own, program.function_get(function as usize)) else {
        return Default::default();
    };
    // A callee with no published body yet is called through its entry cell, which holds its body
    // once that publishes: the region compiled before its callees still calls them natively.
    let candidates = direct_callees_in_lane(machine, own, function, program, body);
    for callees in &candidates {
        crate::compiled::bind_region_callees(callees, own);
    }
    crate::compiled::RegionCalls::direct(candidates)
}

#[path = "loop_tier/field_reads.rs"]
mod field_reads;
use self::field_reads::*;

/// The descriptors of the dynamic field reads of `region` native code makes itself.
fn native_field_loads(
    machine: &Vm,
    own: Option<&super::LaneView>,
    region: &crate::compiled::LoopRegion,
) -> Vec<Vec<crate::compiled::NativeFieldLoad>> {
    let (properties_base, properties_len) = machine.heap_reads().native_property_values();
    let available = machine.heap_reads().object_record_base().is_some()
        && !properties_base.is_null()
        && properties_len > 0;
    // Each read's lane record hint names the storage form its receivers had (`own_field_hint`),
    // which code that embeds its shapes guards whole. Base regions read the live cache instead,
    // whose entries name no form (the caller passes no view for one).
    let reads = field_read_pcs(region);
    region
        .fields
        .iter()
        .enumerate()
        .map(|(index, field)| {
            if available && region.inlining.is_none() && region.is_dynamic_field(index) {
                let hint = own
                    .zip(reads.get(&index))
                    .and_then(|(view, pc)| view.own_field_hint(*pc));
                machine
                    .native_field_load_descriptors(field.cache_site)
                    .into_iter()
                    .map(|load| crate::compiled::NativeFieldLoad {
                        formed: hint,
                        ..load
                    })
                    .collect()
            } else {
                Default::default()
            }
        })
        .collect()
}

/// The descriptors of the stores of `region`, by cache site: native
/// code stores in place through the arms they give (`site_store_plan`), as a read does.
fn native_store_loads(
    machine: &Vm,
    region: &crate::compiled::LoopRegion,
    r: Registers,
) -> Vec<(u16, Vec<crate::compiled::NativeFieldLoad>)> {
    let available =
        machine.heap_reads().object_record_base().is_some() && region.inlining.is_none();
    // A receiver the region keeps stores through the same arms: a store with no read of its
    // field carries no projected slot (`Lowering::loop_stores`), and with no arm it would leave.
    // A store through a receiver the region never writes takes the live receiver's own slot as its edge fact
    // (`store_loads_or_entry`): with neither, its row runs the generic site path every iteration.
    let invariant = region.instructions().iter().filter_map(|instruction| {
        instruction
            .field_store_register()
            .map(|_| instruction.cache_site_index())
    });
    let mut sites: Vec<u16> = region
        .dynamic_store_sites()
        .chain(
            region
                .field_store_sites
                .iter()
                .map(|store| store.cache_site),
        )
        .chain(invariant)
        .collect();
    sites.sort_unstable();
    sites.dedup();
    sites
        .into_iter()
        .filter(|_| available)
        .map(|site| (site, store_loads_or_entry(machine, region, site, r)))
        .collect()
}

/// A store site's loads: what its cache entry holds, or, where it holds none, the edge fact of the live receiver
/// the loop enters with (`Vm::native_field_load_of`). The latter needs a receiver register the loop never writes,
/// so the one object the entry saw is the one every iteration stores to; the entry guards its shape
/// (`osr_compile::loop_shapes`), and the store's row is planned from that shape, not from an observation.
fn store_loads_or_entry(
    machine: &Vm,
    region: &crate::compiled::LoopRegion,
    site: u16,
    r: Registers,
) -> Vec<crate::compiled::NativeFieldLoad> {
    let cached = machine.native_field_load_descriptors(site);
    if !cached.is_empty() {
        return cached;
    }
    let code = region.instructions();
    let Some(store) = code.iter().find(|instruction| {
        instruction.field_store_register().is_some() && instruction.cache_site_index() == site
    }) else {
        return cached;
    };
    let Some(receiver) = store.field_store_register() else {
        return cached;
    };
    if code.iter().any(|instruction| {
        instruction
            .written_registers()
            .any(|written| written == receiver)
    }) {
        return cached;
    }
    machine
        .native_field_load_of(r.get(receiver), store.atom_index())
        .into_iter()
        .collect()
}

/// The running activation's function in `code`, the context's program: its index, body and
/// decoded code, and the program's constants, from which a loop site's region is analyzed.
pub(crate) fn loop_function_in_lane(
    cx: *mut LaneContext,
    code: &ResidualProgram,
) -> Option<(
    u32,
    &quench_runtime::bytecode::Function,
    Vec<WideInstruction>,
    Vec<Value>,
)> {
    let machine = unsafe { vm(cx) };
    let function_index = machine.lane_stack.top_frame().map_or_else(
        || machine.frames[unsafe { (*cx).frame() }].function,
        |activation| activation.function(),
    );
    let function = code.function_get(function_index as usize)?;
    let constants = machine
        .programs
        .constants(unsafe { (*cx).program })
        .to_vec();
    Some((
        function_index,
        function,
        function.instructions().collect(),
        constants,
    ))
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
    let (function_index, function, decoded, constants) = loop_function_in_lane(cx, code)?;
    // A native method the loop holds inline is run in place by the lane (`intrinsic_call`), so its call
    // is no exit of the region (`native_method_call`). The lane run owns the VM here.
    // A member of a Stable global read by name (`Math.abs`) is one too (`Vm::native_callees`).
    let machine = unsafe { vm(cx) };
    let members = machine.native_callees(code, function_index, &decoded);
    let natives: Vec<bool> = (0..decoded.len())
        .map(|pc| {
            crate::compiled::native_method_call(machine, &decoded, pc)
                || members[pc].is_some_and(|(_, native, _)| {
                    crate::compiled::inlines_in_loop_call(
                        native,
                        quench_runtime::bytecode::ImmediateLayout::argument_count(
                            decoded[pc].imm(),
                        ),
                    )
                })
        })
        .collect();
    crate::compiled::analyze_osr_region_detailed(
        function,
        &decoded,
        &constants,
        &code.field_sites,
        code.shared_register_root_masks(function_index),
        site.header,
        site.backedge,
        crate::compiled::MethodCalls::Exit,
        &|pc| natives.get(pc).copied().unwrap_or(false),
    )
    .ok()
}

/// The depth-zero capture slots the running function reads that hold typed arrays now (an observation
/// the compiled loop's entry checks): a loop indexing such a capture views it as a typed array.
pub(crate) fn typed_capture_slots(cx: *mut LaneContext) -> Vec<u16> {
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let Some((_, function, _, _)) = loop_tier::loop_function_in_lane(cx, code) else {
        return Vec::new();
    };
    let mut slots: Vec<u16> = function
        .instructions()
        .filter(|instruction| {
            instruction.op() as u16 == quench_runtime::staged::LOAD_CAPTURE_ROW
                && instruction.capture_depth() == 0
        })
        .map(|instruction| {
            quench_runtime::bytecode::ImmediateLayout::capture_slot(instruction.imm())
        })
        .collect();
    slots.sort_unstable();
    slots.dedup();
    slots.retain(|slot| {
        super::read_capture_value::<true>(cx, 0, *slot).is_some_and(|value| {
            unsafe { vm(cx) }
                .typed_array_elements_in_lane(value, false)
                .is_some()
        })
    });
    slots
}

/// The depth-zero capture slots the running function reads that hold int32s now (an observation
/// the compiled loop's entry guard checks): a loop's integer arithmetic on such a capture stays int32.
pub(crate) fn int_capture_slots(cx: *mut LaneContext) -> Vec<u16> {
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let Some((_, function, _, _)) = loop_function_in_lane(cx, code) else {
        return Vec::new();
    };
    let mut slots: Vec<u16> = function
        .instructions()
        .filter(|instruction| {
            instruction.op() as u16 == quench_runtime::staged::LOAD_CAPTURE_ROW
                && instruction.capture_depth() == 0
        })
        .map(|instruction| {
            quench_runtime::bytecode::ImmediateLayout::capture_slot(instruction.imm())
        })
        .collect();
    slots.sort_unstable();
    slots.dedup();
    slots.retain(|slot| {
        super::read_capture_value::<true>(cx, 0, *slot)
            .is_some_and(|value| value.as_int().is_some())
    });
    slots
}

/// Whether `instruction` is a `LoadCapture`: the shared decode's answer, with its result flags
/// set aside.
// HAND-WRITTEN [Operation LoadCapture]
// Why: matches a decoded LoadCapture row by its variant to recognize capture loads for the loop tier
// Delete by: a reads query on the staged row (staged/effects.rs) should report capture loads, replacing this variant match
fn is_capture_load(instruction: &quench_runtime::bytecode::WideInstruction) -> bool {
    matches!(
        crate::compiled::decoded_completed(instruction),
        Some(quench_runtime::staged::Operation::LoadCapture { .. })
    )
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
