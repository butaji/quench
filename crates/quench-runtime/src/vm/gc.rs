mod collection_boundary;
use super::*;
use super::{module::ModuleRecord, promise::PromiseState};
use std::sync::atomic::{AtomicU64, Ordering};

/// The VM-side collection phases the heap's profile keeps (`GcProfile::vm_phase_nanos`), past
/// the owner edges and the root gathering.
#[cfg(any(feature = "profile-aggregate", feature = "profile-gc-time"))]
const VM_PHASE_SHAPE_TRACE_SETUP: usize = 2;
#[cfg(any(feature = "profile-aggregate", feature = "profile-gc-time"))]
const VM_PHASE_AFTER_COLLECTION: usize = 3;

mod collection_policy;
mod dead_state_pruning;
mod incremental_roots;
mod job_queue;
mod owned_roots;
mod shape_compaction;
mod shape_trace;

use owned_roots::OwnedRoots;
use shape_trace::{ParallelShapeTrace, chain_shape_attributes, shape_trace_of};

// RayTrace's allocation trace shows about 40–43% of its shape table is
// unreachable after each collection. Compact only once at least half the
// table is dead, amortizing the rebuild and cache invalidation across GCs.
const SHAPE_COMPACTION_MIN_RECLAIM_DENOMINATOR: usize = 2;

/// The closure reads of the VM's programs, which a full collection traces closure
/// environments through (`heap::EnvironmentTrace`).
struct ProgramClosureReads<'a> {
    programs: &'a ProgramStore,
    lexical_this: Atom,
}

impl crate::heap::ClosureReadSource for ProgramClosureReads<'_> {
    fn closure_reads(&self, program: u32) -> Option<&crate::bytecode::ClosureReads> {
        self.programs
            .residual(ProgramId::from_raw(program))?
            .closure_reads
            .as_deref()
    }

    fn lexical_this(&self) -> Atom {
        self.lexical_this
    }

    fn projection_function(&self) -> u32 {
        ROOT_FUNCTION_ID
    }

    fn slot_is_projection(&self, program: u32, function: u32, slot: u16) -> bool {
        // Global lexical slots count as bindings, whatever script is being evaluated.
        self.may_hold_projections(function)
            && !self
                .programs
                .root_slot_is_binding(ProgramId::from_raw(program), slot, true)
    }
}

/// Pooled frames a full collection keeps (`Vm::frame_pool`): a depth ordinary call chains
/// reach between collections, each frame bounded by `RETAINED_FRAME_VALUES` per buffer.
const POOLED_FRAMES_KEPT_BY_FULL_COLLECTIONS: usize = 64;

fn shape_reclaim_threshold_met(shape_count: usize, unreachable: usize) -> bool {
    unreachable >= shape_count.div_ceil(SHAPE_COMPACTION_MIN_RECLAIM_DENOMINATOR)
}

pub(super) fn active_shape_attributes(
    shapes: &[Shape],
    shape: u32,
) -> Vec<Option<(property_key::PropertyKey, ShapeAttributes)>> {
    shape_lookup::owned_slots(shapes, shape)
        .unwrap_or_else(|| chain_shape_attributes(shapes, shape))
}

mod root_gathering;
mod shape_append;

/// Filter bits per owned-roots owner: a marked object probes the map only when its bit is
/// set, so the hundreds of owners cost the millions of marked objects one bit test each.
const OWNED_ROOT_FILTER_BITS_PER_OWNER: usize = 16;

/// Which owners `OwnedRoots` may hold: one bit per owner, by a hash of its identity.
pub(super) struct OwnedRootFilter {
    words: Vec<u64>,
    /// `words.len() * 64 - 1`; the bit count is a power of two.
    mask: usize,
}

impl OwnedRootFilter {
    fn new(roots: &OwnedRoots) -> Self {
        // No owner holds roots: no probe can hit, and `may_hold` reads the empty words.
        if roots.is_empty() {
            return Self {
                words: Vec::new(),
                mask: 0,
            };
        }
        let bits = (roots.len() * OWNED_ROOT_FILTER_BITS_PER_OWNER)
            .next_power_of_two()
            .max(u64::BITS as usize);
        let mut filter = Self {
            words: vec![0; bits / u64::BITS as usize],
            mask: bits - 1,
        };
        for owner in roots.keys() {
            let bit = filter.bit(*owner);
            filter.words[bit / u64::BITS as usize] |= 1 << (bit % u64::BITS as usize);
        }
        filter
    }

    #[inline(always)]
    fn bit(&self, owner: Value) -> usize {
        use std::hash::{Hash, Hasher};
        let mut hasher = rustc_hash::FxHasher::default();
        owner.hash(&mut hasher);
        // The high bits of the multiplicative hash spread consecutive heap indices.
        (hasher.finish() >> 32) as usize & self.mask
    }

    #[inline(always)]
    fn may_hold(&self, owner: Value) -> bool {
        if self.words.is_empty() {
            return false;
        }
        let bit = self.bit(owner);
        self.words[bit / u64::BITS as usize] & (1 << (bit % u64::BITS as usize)) != 0
    }
}

/// Traces the marked shapes and owned roots into the heap's collection; returns its finalization jobs.
fn collect_traced_heap(
    heap: &mut crate::heap::Heap,
    programs: &ProgramStore,
    lexical_this: Atom,
    shape_trace: &ParallelShapeTrace<'_>,
    roots: Vec<Value>,
    full: bool,
) -> (Vec<(Value, Value)>, Vec<u32>) {
    let parallel_trace = |trace_kind: GcTraceKind,
                          owner: Value,
                          shape: u32,
                          prototype: bool,
                          roots: &mut Vec<Value>| {
        shape_trace.append(trace_kind, owner, shape, prototype, roots);
    };
    let parallel_object_roots = crate::heap::ParallelObjectRootTrace {
        trace: &parallel_trace,
        seen_shapes: if shape_trace.owned_roots.is_empty() {
            shape_trace.marked_constructor_shapes
        } else {
            &[]
        },
    };
    let closure_reads = ProgramClosureReads {
        programs,
        lexical_this,
    };
    let finalization_jobs = heap.collect_with_object_roots(
        roots,
        |trace_kind, owner, shape, prototype, roots| {
            shape_trace.append(trace_kind, owner, shape, prototype, roots);
        },
        Some(&parallel_object_roots),
        Some(&closure_reads),
        full,
    );
    (finalization_jobs, shape_trace.live_shapes())
}

impl Vm {
    /// A stop-the-world collection, full or minor.
    fn collect_inner(&mut self, _program: &ResidualProgram, full: bool) {
        #[cfg(any(feature = "profile-aggregate", feature = "profile-gc-time"))]
        let mut phase_started = std::time::Instant::now();
        self.begin_collection(full);
        let (owned_roots, external_roots) = self.gather_owned_roots(full);
        #[cfg(any(feature = "profile-aggregate", feature = "profile-gc-time"))]
        self.core.heap.record_vm_gc_phase(0, phase_started);
        #[cfg(any(feature = "profile-aggregate", feature = "profile-gc-time"))]
        {
            phase_started = std::time::Instant::now();
        }
        let mut roots = self.core.heap.take_mark_stack();
        // Under counts, a minor collection may free any old record nothing counted names. The
        // edges the VM writes once (program constants, kept atom strings, startup roots, shape
        // edges) are taken as a minor would take them, where they may name young records, and
        // their records are pinned (`Heap::rc_pin`) so no epoch frees them; when counts
        // restarted, which drops pins, every one is taken and pinned again.
        let rc = self.core.heap.rc_active();
        let repin = rc && self.shape_state.rc_pin_epoch != self.core.heap.rc_pin_epoch();
        let all_roots = full || repin;
        let mut pins = Vec::new();
        self.gather_roots(&mut roots, &mut pins, rc, all_roots, external_roots);
        self.report_memory_before();
        #[cfg(any(feature = "profile-aggregate", feature = "profile-gc-time"))]
        self.core.heap.record_vm_gc_phase(1, phase_started);
        #[cfg(any(feature = "profile-aggregate", feature = "profile-gc-time"))]
        {
            phase_started = std::time::Instant::now();
        }
        #[cfg(any(feature = "profile-aggregate", feature = "profile-gc-time"))]
        self.core
            .heap
            .record_vm_gc_phase(VM_PHASE_SHAPE_TRACE_SETUP, phase_started);
        let (finalization_jobs, live_shapes) =
            self.trace_marked_objects(full, rc, repin, &owned_roots, roots, pins);
        self.finish_collection(full, live_shapes, finalization_jobs);
        self.collection_boundary(full);
        self.report_memory_after();
    }

    /// Records the memory peak before a collection's marking (`QUENCH_TRACE=memory`).
    fn report_memory_before(&self) {
        #[cfg(feature = "profile-memory")]
        if crate::trace::Channel::MemoryPeak.on() {
            let phase = format!("gc_{}_before", self.core.heap.collection_count() + 1);
            self.report_memory_snapshot(&phase);
        }
    }

    /// Records the memory peak after a collection (`QUENCH_TRACE=memory`).
    fn report_memory_after(&self) {
        #[cfg(feature = "profile-memory")]
        if crate::trace::Channel::MemoryPeak.on() {
            let phase = format!("gc_{}_after", self.core.heap.collection_count());
            self.report_memory_snapshot(&phase);
        }
    }

    /// Marks the shape and owned-root edges and collects the heap; returns the finalization
    /// jobs and the shapes still live.
    fn trace_marked_objects(
        &mut self,
        full: bool,
        rc: bool,
        repin: bool,
        owned_roots: &OwnedRoots,
        mut roots: Vec<Value>,
        mut pins: Vec<Value>,
    ) -> (Vec<(Value, Value)>, Vec<u32>) {
        let (marked_shape_bits, marked_constructor_shape_bits) = self.prepare_shape_marks();
        let shape_trace = shape_trace_of(
            &self.shape_state.shapes,
            &self.shape_state.shape_accessors,
            &self.shape_state.shape_constructors,
            &marked_shape_bits,
            &marked_constructor_shape_bits,
            owned_roots,
        );
        self.append_incremental_roots(&shape_trace, full, rc, repin, &mut roots, &mut pins);
        if !full && rc {
            self.shape_state.rc_pinned_shapes = shape_trace.shape_count;
        }
        if rc {
            self.core.heap.rc_pin(&pins);
            self.shape_state.rc_pin_epoch = self.core.heap.rc_pin_epoch();
        }
        roots.append(&mut pins);
        collect_traced_heap(
            &mut self.core.heap,
            &self.program_state.programs,
            self.atom_state.runtime_atoms.lexical_this,
            &shape_trace,
            roots,
            full,
        )
    }

    /// Everything after marking: the weak tables, programs, method caches, lanes, finalization
    /// jobs and abandoned contexts.
    fn finish_collection(
        &mut self,
        full: bool,
        mut live_shapes: Vec<u32>,
        finalization_jobs: Vec<(Value, Value)>,
    ) {
        // The heap's collection counter advanced inside that call, the only path into it: every
        // cache keyed on `CacheEpochs::gc` retires here, before any VM code reads one again.
        self.program_state.cache_epochs.bump_gc();
        self.string_state.concat_memo.clear();
        self.refresh_startup_roots_old();
        #[cfg(any(feature = "profile-aggregate", feature = "profile-gc-time"))]
        let after_collection_started = std::time::Instant::now();
        // The startup snapshot reads its holders' sealed shapes, which no object may hold now.
        live_shapes.extend(self.core.startup_intrinsics.sealed_shapes());
        self.sweep_dead_tables(full);
        self.reclaim_collected_programs(full);
        self.compact_or_retain_method_caches(full, live_shapes);
        self.retire_lane_caches();
        self.queue_finalization_jobs(finalization_jobs);
        self.release_collection_garbage();
        #[cfg(any(feature = "profile-aggregate", feature = "profile-gc-time"))]
        self.core
            .heap
            .record_vm_gc_phase(VM_PHASE_AFTER_COLLECTION, after_collection_started);
    }

    /// Whether every startup root is old now, so the next minor collection may leave them out
    /// (`StartupIntrinsics::roots_old`).
    fn refresh_startup_roots_old(&mut self) {
        if !self.startup_roots_old() {
            let heap = &self.core.heap;
            let old = self
                .startup_intrinsic_roots()
                .all(|value| value.heap_reference().is_none() || heap.is_old(value));
            self.core.startup_intrinsics.roots_old = old;
        }
    }

    fn retire_lane_caches(&mut self) {
        self.prune_first_chunks();
        let heap = &self.core.heap;
        self.lanes
            .lane_stack
            .forget_dead_callees(|value| heap.is_live(value));
        // A lane run this collection interrupts continues under the new epoch: what its
        // stack resolved before names cells the sweep freed (`LaneStack::retire_after_collection`).
        let generation_key = (self.program_state.cache_epochs.gc, self.core.realm.globals);
        self.lanes
            .lane_stack
            .retire_after_collection(generation_key);
        // A swept function's id may go to another record (`RealmNativeProofs`).
        self.lanes.realm_native_proofs.forget();
        crate::vm::engine_calls::retire_running_lane_context();
        self.forget_dead_parked_lanes_and_hints();
    }

    fn queue_finalization_jobs(&mut self, finalization_jobs: Vec<(Value, Value)>) {
        self.core
            .realm
            .jobs
            .extend(
                finalization_jobs
                    .into_iter()
                    .map(|(callback, held)| PendingJob::Call {
                        callback,
                        this: Value::UNDEFINED,
                        args: vec![held],
                    }),
            );
    }

    fn begin_collection(&mut self, full: bool) {
        // A deferred lane activation's registers are no roots; its frame is.
        self.materialize_deferred_lane();
        // The active for-in names words a collection may move or free.
        self.for_in_forget_active();
        self.clear_call_targets();
        self.forget_outer_environments();
        self.program_state.resolved_module_requests.clear();
        if full {
            self.core.host.at_collection_boundary(self.memory_policy());
        } else {
            self.core.host.before_collection();
        }
        #[cfg(feature = "profile-memory")]
        if crate::trace::Channel::FunctionUse.on() {
            self.report_function_use();
        }
        self.shape_state
            .constructed_shapes
            .fill(super::provenance::ConstructedShape::EMPTY);
        // Atom strings are not kept, so a collection may free a cached key string.
        self.object_tables.enumerable_key_value_lists.clear();
        self.shape_proofs.preshaped_receivers.clear();
        // The sampled receivers may be freed; the counts stay as hints.
        self.forget_learned_receiver_samples();
        // Prepared regexp subjects share their strings' text: kept across a collection, they
        // would keep a dropped subject's text alive however large, as no string holds them.
        self.string_state.regexp_subjects.clear();
        if full {
            self.trim_frame_pool();
        }
        #[cfg(feature = "profile-aggregate")]
        for (index, frame) in self.call_stack.frames.iter().enumerate() {
            self.core.profile.gc_frame(
                frame.program.raw(),
                frame.function,
                frame.pc as u32,
                index + 1 == self.call_stack.frames.len(),
            );
        }
    }

    fn sweep_dead_tables(&mut self, full: bool) {
        // Heap weak fields are pruned during collection. Prune the VM-owned
        // weak function cache before any post-collection cleanup can allocate
        // into newly freed slots.
        let heap = &self.core.heap;
        // SAFETY: native lane bodies cannot collect; sweep has finished and
        // no cleanup allocation can yet reuse a dead function locator.
        unsafe {
            self.program_state
                .programs
                .retire_dead_native_calls(|callee| heap.is_live(callee));
        }
        self.program_state
            .programs
            .prune_owned_script_realms(|realm| heap.weak_value(realm).is_some());
        // Under reference counts a minor collection frees old closures too.
        self.prune_function_values(full || self.core.heap.rc_active());
        self.prune_module_functions();
        self.prune_wasm_exported_functions();
        // A home stays reachable through its environment; entries of swept environments go
        // before their slots can name new cells.
        let heap = &self.core.heap;
        self.object_tables
            .private_homes
            .retain(|key, _| heap.is_live(key.environment));
        self.shape_proofs
            .private_site_homes
            .prune_dead(|value| heap.is_live(value));
        self.shape_proofs
            .private_classes
            .prune_dead(|value| heap.is_live(value));
    }

    fn reclaim_collected_programs(&mut self, full: bool) {
        if full && self.program_state.programs.has_unchecked_reclaimable() {
            self.reclaim_unreferenced_programs();
        }
        if full {
            self.release_lowered_tier0();
        }
        if full {
            self.core.heap.set_reclaimable_programs_after_full(
                self.program_state.programs.settled_reclaimable_bytes(),
            );
        }
    }

    fn compact_or_retain_method_caches(&mut self, full: bool, live_shapes: Vec<u32>) {
        // Do shape work immediately after sweep. In particular, dead method
        // cache handles must be pruned before any runtime cleanup can allocate
        // a new heap cell into a freed slot.
        if full && self.should_compact_live_shapes(&live_shapes) {
            #[cfg(feature = "profile-aggregate")]
            self.snapshot_method_caches(0);
            self.compact_live_shapes(live_shapes);
            // Compaction renumbers the shapes: pins taken stay, but which shapes they cover is
            // not known by index any more.
            self.shape_state.rc_pinned_shapes = 0;
        } else {
            self.retain_live_method_caches();
        }
    }

    fn release_collection_garbage(&mut self) {
        self.object_tables
            .descriptors
            .retain(|(object, _), _| self.core.heap.is_live(*object));
        let abandoned = self.core.heap.take_abandoned_contexts();
        for context in abandoned.jobs {
            self.release_job_context(context);
        }
        if !abandoned.promises.is_empty() {
            self.core.host.release_promise_contexts(&abandoned.promises);
        }
        self.prune_dead_promise_and_string_tables();
        (self.core.host_statics.after_collection)(&mut crate::CollectionContext::new(
            &mut *self.core.host,
            &mut self.core.heap,
        ));
    }
}

#[cfg(test)]
mod tests;
