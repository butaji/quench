//! The mark driver: a collection's object roots, and the work loop that drains each mark's worklist.

use super::*;

impl Heap {
    pub(crate) fn collect_with_object_roots(
        &mut self,
        roots: impl IntoIterator<Item = Value>,
        mut object_roots: impl FnMut(GcTraceKind, Value, quench_edge::ShapeId, bool, &mut Vec<Value>),
        parallel_object_roots: Option<&ParallelObjectRootTrace<'_>>,
        closure_reads: Option<&dyn ClosureReadSource>,
        full: bool,
    ) -> Vec<(Value, Value)> {
        let full = self.start_collection(full);
        let mut cycle = self.open_collection(full);
        self.seed_roots(&mut cycle, roots);
        if !full {
            self.carry_remembered(&mut cycle);
        }
        #[cfg(debug_assertions)]
        Self::pin_remembered(&mut cycle);
        let environment_reads = self.plan_environment_trace(&mut cycle);
        let mut environments =
            EnvironmentTrace::new(closure_reads.filter(|_| full), environment_reads);
        self.trace_marks(
            &mut cycle,
            &mut object_roots,
            parallel_object_roots,
            &mut environments,
        );
        #[cfg(debug_assertions)]
        self.verify_marks(&cycle, &mut object_roots, closure_reads, environment_reads);
        let finalization_jobs = self.finish_marking(&mut cycle, environments);
        let swept = self.sweep_marked(&mut cycle);
        self.finish_sweep(&cycle, swept, closure_reads.is_some());
        finalization_jobs
    }

    #[cfg(debug_assertions)]
    #[inline]
    pub(super) fn snapshot_record_marks(&self) -> Vec<Vec<u64>> {
        self.record_families()
            .iter()
            .map(|(family, _)| family.snapshot_marks())
            .collect()
    }

    #[cfg(debug_assertions)]
    #[inline]
    pub(super) fn restore_record_marks(&mut self, marks: &[Vec<u64>]) {
        for ((family, _), marks) in self.record_families_mut().into_iter().zip(marks) {
            family.restore_marks(marks);
        }
    }

    /// Marks everything `work` reaches, with the closure environments it reaches through
    /// `environments` and the weak map values through `ephemerons`. With `parallel`, work
    /// larger than its `round_minimum` is marked in parallel rounds (`mark_work_in_rounds`);
    /// smaller work is marked on this thread, value by value (`drain_work`), as is all of it
    /// without. Either way marking ends when no work and no environment edge is left.
    // Kept out of `collect_with_object_roots`: inlined there, the visit loop shares registers
    // with the whole collection, and cachegrind counted spills in every visit.
    #[inline(never)]
    pub(super) fn mark_work(
        &mut self,
        work: &mut Vec<Value>,
        object_roots: &mut impl FnMut(GcTraceKind, Value, quench_edge::ShapeId, bool, &mut Vec<Value>),
        parallel: Option<parallel_mark::ParallelMark<'_>>,
        ephemerons: &mut weak::EphemeronWork,
        trace_kind: GcTraceKind,
        environments: &mut EnvironmentTrace<'_>,
    ) {
        let mut ctx = MarkCtx {
            work,
            object_roots,
            ephemerons,
            trace_kind,
            environments,
            last_proto: PushedProtos::default(),
        };
        let Some(parallel) = parallel else {
            self.drain_work::<false, _>(&mut ctx, 0);
            return;
        };
        self.mark_work_in_rounds(&mut ctx, parallel);
    }

    /// `mark_work` with a parallel mark: drains work until a round is due, runs the round,
    /// and visits the environments its workers left before draining again.
    // Kept out of line: `collect_with_object_roots` then inlines one serial visit
    // (`mark_value`), and with it the children walks, as before parallel rounds existed.
    #[inline(never)]
    pub(super) fn mark_work_in_rounds<R: FnMut(GcTraceKind, Value, quench_edge::ShapeId, bool, &mut Vec<Value>)>(
        &mut self,
        ctx: &mut MarkCtx<'_, '_, R>,
        parallel: parallel_mark::ParallelMark<'_>,
    ) {
        let mut left_to_collector = Vec::new();
        while self.drain_work::<true, _>(ctx, parallel.round_minimum) {
            self.mark_parallel_round(
                parallel,
                ctx.work,
                &mut left_to_collector,
                ctx.object_roots,
                ctx.ephemerons,
                ctx.trace_kind,
                ctx.environments,
            );
            // A worker counted the visit of an environment it left.
            while let Some(environment) = left_to_collector.pop() {
                self.mark_value(environment, ctx);
            }
        }
    }

    /// Brings in the record of `value` when it is a direct object, array or function, the record
    /// its visit reads first. `drain_work` calls it on the next value of the stack.
    #[inline(always)]
    fn prefetch_visit(&self, value: Value) {
        if let Some(id) = value.direct_object_index() {
            self.object_records.prefetch_record(id);
        } else if let Some(id) = value.direct_array_index() {
            self.array_records.prefetch_record(id);
        } else if let Some(id) = value.direct_function_index() {
            self.function_records.prefetch_record(id);
        }
    }

    /// Marks `work` value by value until no work and no environment edge is left (`false`)
    /// or, with `ROUNDS`, until more than `round_minimum` values wait (`true`): a parallel
    /// round then takes them. Without `ROUNDS` the loop tests nothing per value but the
    /// stack, as the serial mark did before rounds existed.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn drain_work<const ROUNDS: bool, R>(
        &mut self,
        ctx: &mut MarkCtx<'_, '_, R>,
        round_minimum: usize,
    ) -> bool
    where
        R: FnMut(GcTraceKind, Value, quench_edge::ShapeId, bool, &mut Vec<Value>),
    {
        loop {
            if ROUNDS && ctx.work.len() > round_minimum {
                return true;
            }
            let Some(value) = ctx.work.pop() else {
                if !ctx.environments.has_pending() {
                    return false;
                }
                self.trace_environment_edges(ctx.environments, ctx.work);
                continue;
            };
            if let Some(&next) = ctx.work.last() {
                self.prefetch_visit(next);
            }
            self.mark_value(value, ctx);
        }
    }
}
