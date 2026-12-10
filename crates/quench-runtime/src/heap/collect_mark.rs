//! The mark phases of a collection: what it opens with, its roots and remembered owners, the
//! trace of those roots, the debug verifiers of the marks, and the end of the mark. The sweep
//! that follows is in `collect_sweep`.

use super::*;

/// What one collection carries from one of its phases to the next.
pub(super) struct Cycle {
    /// A full collection (`start_collection`), else a minor one.
    pub(super) full: bool,
    pub(super) age: PromotionAge,
    /// A minor collection that leaves survivors young carries the old owners that may point at
    /// them to the next one (`carried_owners`).
    pub(super) carries_owners: bool,
    pub(super) trace_started: Option<std::time::Instant>,
    /// The mark stack: the roots, then a minor collection's remembered writes.
    pub(super) work: Vec<Value>,
    /// Under `carries_owners`, the old owners that may point at what stays young.
    pub(super) remembered_owners: Vec<Value>,
    /// Whether a full collection traces closure environments through what closures read.
    pub(super) trims_environments: bool,
    #[cfg(any(feature = "profile-aggregate", feature = "profile-gc-time"))]
    pub(super) mark_started: std::time::Instant,
    #[cfg(feature = "profile-aggregate")]
    pub(super) allocations_between_collections: u64,
    #[cfg(debug_assertions)]
    pub(super) verify_roots: Vec<Value>,
    /// The records the debug verifier of a minor collection pins (`debug_verify_minor`).
    #[cfg(debug_assertions)]
    pub(super) pinned: Vec<Value>,
}

impl Heap {
    /// Opens a collection after `start_collection`: the accounting and the shared state its marks
    /// must not keep, then the counts and clears its marking starts from.
    pub(super) fn open_collection(
        &mut self,
        full: bool,
        trace_started: Option<std::time::Instant>,
    ) -> Cycle {
        // No reference to a small string's view outlives the shared borrow it came from.
        self.small_views.clear();
        let age = self.promotion_age();
        self.release_shared_state();
        self.enter_marking(full);
        #[cfg(feature = "profile-aggregate")]
        let allocations_between_collections = self.allocated_since_collection() as u64;
        #[cfg(any(feature = "profile-aggregate", feature = "profile-gc-time"))]
        let mark_started = std::time::Instant::now();
        self.reset_for_marking(full);
        Cycle {
            full,
            age,
            carries_owners: !full && age.ages(),
            trace_started,
            work: Vec::new(),
            remembered_owners: Vec::new(),
            trims_environments: false,
            #[cfg(any(feature = "profile-aggregate", feature = "profile-gc-time"))]
            mark_started,
            #[cfg(feature = "profile-aggregate")]
            allocations_between_collections,
            #[cfg(debug_assertions)]
            verify_roots: Vec::new(),
            #[cfg(debug_assertions)]
            pinned: Vec::new(),
        }
    }

    /// Releases the state a collection's marks must not keep: the shared unit strings are no roots,
    /// the materialized text is charged, and the array storage proofs the sweep may invalidate go.
    fn release_shared_state(&mut self) {
        // One the sweep frees must not be handed out.
        if let Some(strings) = &mut self.ascii_unit_strings {
            strings.fill(Value::UNDEFINED);
        }
        self.charge_materialized_text();
        // The sweep may free an array whose record a later array reuses.
        retire_array_storage_proofs();
    }

    /// Enters the marking state of a collection and counts it.
    fn enter_marking(&mut self, full: bool) {
        debug_assert_eq!(self.collection_state, CollectionState::Idle);
        self.collection_state = if full {
            CollectionState::FullMarking
        } else {
            CollectionState::MinorMarking
        };
        // Live slots grow only by allocation and shrink only by sweeping, so the peak is
        // observed here and when it is reported rather than on every allocation.
        self.peak_live = self.peak_live.max(self.live_slots());
        self.collections += 1;
        self.marked_prototypes = [None; MARKED_PROTOTYPE_WAYS];
    }

    /// The counts a collection makes by kind, the reference-count start of a full one, and, for a
    /// full one, the marks and remembered sets it clears.
    fn reset_for_marking(&mut self, full: bool) {
        #[cfg(feature = "profile-aggregate")]
        let mark_clear_started = std::time::Instant::now();
        #[cfg(any(feature = "profile-aggregate", feature = "profile-gc-time"))]
        if full {
            self.gc_profile.full_collections += 1;
        } else {
            self.gc_profile.minor_collections += 1;
            #[cfg(feature = "profile-aggregate")]
            {
                self.gc_profile.aggregate.remembered_owner_scans += self.remembered.len() as u64;
                self.gc_profile.aggregate.young_cells_swept += self.young.count() as u64;
            }
        }
        if full && self.rc_active {
            self.rc_full_start();
        }
        if full {
            Self::clear_marks(&self.marks);
            self.remembered.clear();
            self.remembered_marks.fill(0);
            self.carried_owners.clear();
            // A full collection promotes every survivor, aged or not.
            self.aged.clear();
            for (family, _) in self.record_families_mut() {
                family.clear_marks();
                family.forget_ages();
            }
        }
        #[cfg(feature = "profile-aggregate")]
        if full {
            self.gc_profile.mark_clear_nanos += mark_clear_started.elapsed().as_nanos() as u64;
        }
    }

    /// The roots a collection marks from, as its mark stack: the given roots, then the heap's root
    /// table. The debug verifier keeps the roots, and a minor collection's records it pins.
    pub(super) fn seed_roots(&mut self, cycle: &mut Cycle, roots: impl IntoIterator<Item = Value>) {
        // The roots become the mark stack: collecting a vector's own iterator keeps its
        // buffer, so a collection holds one root-sized buffer, not a copy beside it.
        let mut work: Vec<Value> = roots.into_iter().collect();
        work.reserve(self.roots.slot_count());
        work.extend(self.roots.values());
        #[cfg(debug_assertions)]
        {
            cycle.verify_roots.clone_from(&work);
            if !cycle.full {
                for (family, handle) in self.record_families() {
                    family.for_each_marked(&mut |id| cycle.pinned.push(handle(id)));
                }
            }
        }
        cycle.work = work;
    }

    /// What a minor collection starts from besides its roots: the owners it carries, and the
    /// writes the barriers logged (`carried_owners`).
    pub(super) fn carry_remembered(&mut self, cycle: &mut Cycle) {
        #[cfg(feature = "profile-aggregate")]
        {
            self.gc_profile.aggregate.remembered_owner_scans +=
                self.record_families()
                    .iter()
                    .map(|(family, _)| family.remembered_count())
                    .sum::<usize>() as u64;
        }
        // What the barriers logged since the last collection is carried to the next one
        // (`carried_owners`); what the last one carried is traced, then dropped.
        if cycle.carries_owners {
            self.aged.resize(self.marks.len(), 0);
            cycle
                .remembered_owners
                .extend(self.remembered.iter().map(|&index| Value::heap(index)));
        }
        self.log_minor_writes(cycle);
    }

    /// The writes the barriers logged, pushed onto the mark stack. The newborn records are named
    /// while the carried owners are still marked old, so only the barriers' log needs excluding.
    fn log_minor_writes(&mut self, cycle: &mut Cycle) {
        let age = cycle.age;
        let written = self.record_families_mut().map(|(family, _)| {
            let written = family.take_remembered();
            family.prepare_minor(&written, age);
            written
        });
        for owner in std::mem::take(&mut self.carried_owners) {
            self.write_barrier(owner);
        }
        for ((family, handle), mut logged) in self.record_families_mut().into_iter().zip(written) {
            let written = logged.len();
            logged.extend(family.take_remembered());
            let first = cycle.work.len();
            cycle.work.extend(logged.into_iter().map(handle));
            if cycle.carries_owners {
                cycle
                    .remembered_owners
                    .extend_from_slice(&cycle.work[first..first + written]);
            }
        }
        if self.rc_active {
            let started = std::time::Instant::now();
            self.rc_marking = true;
            self.rc_pre_mark(&mut cycle.work);
            self.rc_trace[0] = started.elapsed().as_micros() as u64;
        }
    }

    /// The records a minor collection's debug verifier pins: the old records it was seeded with,
    /// then the remembered writes it pushed (`debug_verify_minor`).
    #[cfg(debug_assertions)]
    #[inline]
    pub(super) fn pin_remembered(cycle: &mut Cycle) {
        if !cycle.full {
            let from = cycle.verify_roots.len();
            cycle.pinned.extend_from_slice(&cycle.work[from..]);
        }
    }

    /// How the closure environments of this collection are traced. A full collection trims them
    /// through what closures can read once the live set has grown since the last one that did:
    /// environments over-captured since then are what grew it, and slots cleared before stay
    /// cleared. Between them the trace's per-environment state would only add to each full
    /// collection's peak (V8-v7 max RSS +50 to +156 KiB on most fixtures when every full
    /// collection traced).
    #[inline]
    pub(super) fn plan_environment_trace(&self, cycle: &mut Cycle) -> EnvironmentReads {
        cycle.trims_environments = cycle.full && self.environment_trim_due();
        if cycle.trims_environments {
            EnvironmentReads::Closures
        } else {
            EnvironmentReads::Projections
        }
    }

    /// A minor collection's remembered owners, visited before the mark stack: each one's children
    /// are pushed, and its ephemerons are judged against the marks.
    fn visit_remembered_owners(
        &self,
        work: &mut Vec<Value>,
        object_roots: &mut impl FnMut(GcTraceKind, Value, u32, bool, &mut Vec<Value>),
        ephemerons: &mut weak::EphemeronWork,
    ) {
        let properties = &self.properties;
        let mut last_proto = PushedProtos::default();
        for index in self.remembered.iter().copied() {
            let value = Value::heap(index);
            if let Some(cell) = self.get(value) {
                Self::children(
                    value,
                    cell,
                    properties,
                    work,
                    object_roots,
                    GcTraceKind::Collection,
                    &mut last_proto,
                );
                let mark_bits = mark_bits!(self);
                ephemerons.remembered(value, cell, |target| mark_bits.is_marked(target), work);
            }
        }
    }

    /// Marks everything the mark stack reaches (`mark_work`): a minor collection first visits the
    /// remembered owners, then the ephemerons and environments the roots reach are traced.
    pub(super) fn trace_marks(
        &mut self,
        cycle: &mut Cycle,
        object_roots: &mut impl FnMut(GcTraceKind, Value, u32, bool, &mut Vec<Value>),
        parallel_object_roots: Option<&ParallelObjectRootTrace<'_>>,
        environments: &mut EnvironmentTrace<'_>,
    ) {
        let full = cycle.full;
        let work = &mut cycle.work;
        #[cfg(feature = "profile-aggregate")]
        {
            self.gc_profile.aggregate.roots += work.len() as u64;
            self.gc_profile.aggregate.max_worklist = self
                .gc_profile
                .aggregate
                .max_worklist
                .max(work.len() as u64);
        }
        let mut ephemerons = weak::EphemeronWork::default();
        if !full {
            self.visit_remembered_owners(work, object_roots, &mut ephemerons);
        }
        let parallel = self.parallel_mark(parallel_object_roots);
        self.mark_work(
            work,
            object_roots,
            parallel,
            &mut ephemerons,
            GcTraceKind::Collection,
            environments,
        );
    }

    /// The debug verifiers of the marks a collection made, which count nothing (`debug_verify_full`
    /// for a full collection, `debug_verify_minor` otherwise).
    #[cfg(debug_assertions)]
    pub(super) fn verify_marks(
        &mut self,
        cycle: &Cycle,
        object_roots: &mut impl FnMut(GcTraceKind, Value, u32, bool, &mut Vec<Value>),
        closure_reads: Option<&dyn ClosureReadSource>,
        environment_reads: EnvironmentReads,
    ) {
        let rc_marking = std::mem::replace(&mut self.rc_marking, false);
        if cycle.full {
            self.debug_verify_full(
                &cycle.verify_roots,
                object_roots,
                closure_reads,
                environment_reads,
            );
        } else {
            self.debug_verify_minor(&cycle.verify_roots, &cycle.pinned, object_roots);
        }
        self.rc_marking = rc_marking;
    }

    /// The reference-counting check of the marks: a full collection judges its suspects, and a
    /// minor one marks through the candidates it leaves for the next full collection to judge.
    pub(super) fn rc_verify_marks(
        &mut self,
        cycle: &mut Cycle,
        object_roots: &mut impl FnMut(GcTraceKind, Value, u32, bool, &mut Vec<Value>),
        environments: &mut EnvironmentTrace<'_>,
    ) {
        if self.rc_active && crate::trace::Dev::RcVerify.on() {
            if cycle.full {
                self.rc_check_suspects();
            } else {
                // The candidates the mark left are kept, and marked through, for the next
                // full collection to judge.
                let suspects = self.rc_unmarked_candidates();
                cycle.work.extend(suspects.iter().copied());
                self.rc_suspects.extend(suspects);
                let mut ephemerons = weak::EphemeronWork::default();
                self.mark_work(
                    &mut cycle.work,
                    object_roots,
                    None,
                    &mut ephemerons,
                    GcTraceKind::Collection,
                    environments,
                );
            }
        }
    }

    /// Ends the mark: the environments' unread slots are cleared, the mark stack is handed to the
    /// next collection, the weak entries are pruned, the reference counts close their epoch, and
    /// the mark's time is recorded. Returns the finalization jobs the prune found.
    pub(super) fn finish_marking(
        &mut self,
        cycle: &mut Cycle,
        environments: EnvironmentTrace<'_>,
    ) -> Vec<(Value, Value)> {
        self.rc_marking = false;
        self.clear_unread_environment_slots(environments);
        let mut work = std::mem::take(&mut cycle.work);
        work.clear();
        self.mark_stack = work;
        let finalization_jobs = self.prune_weak_entries(cycle.full, cycle.age);
        if self.rc_active {
            let started = std::time::Instant::now();
            if cycle.full {
                self.rc_full_end()
            } else {
                self.rc_epoch()
            }
            self.rc_trace[1] = started.elapsed().as_micros() as u64;
        }
        #[cfg(any(feature = "profile-aggregate", feature = "profile-gc-time"))]
        self.record_mark_time(cycle.full, cycle.mark_started);
        finalization_jobs
    }

    /// The mark's time, in total and by collection kind (`GcProfile`).
    #[cfg(any(feature = "profile-aggregate", feature = "profile-gc-time"))]
    fn record_mark_time(&mut self, full: bool, mark_started: std::time::Instant) {
        let mark_nanos = mark_started.elapsed().as_nanos() as u64;
        self.gc_profile.mark_nanos += mark_nanos;
        *if full {
            &mut self.gc_profile.full_mark_nanos
        } else {
            &mut self.gc_profile.minor_mark_nanos
        } += mark_nanos;
    }
}
