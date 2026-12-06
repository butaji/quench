//! One parallel mark round: the workers' stacks, their splitting, and the batches they leave
//! for the collector.

use super::visit::Visit;
use super::*;

/// The divisor of a split: the marker keeps the lower part of its stack, and hands the worker
/// the upper half.
const SPLIT_DIVISOR: usize = 2;

/// What every marker of one parallel round shares.
#[derive(Clone, Copy)]
struct ParallelRound<'scope> {
    view: ParallelMarkView<'scope>,
    batches: &'scope Mutex<Vec<ParallelMarkBatch>>,
    object_roots: Option<&'scope ParallelObjectRootTrace<'scope>>,
    trace_kind: GcTraceKind,
    /// The stacks split off for the pool that no worker has taken yet.
    waiting: &'scope AtomicUsize,
    /// The pool's workers: a marker splits its stack only while fewer stacks than this wait.
    /// A waiting stack is one an idle worker can take; more would only queue. Splitting at
    /// every crossing of `PARALLEL_MARK_SPLIT_THRESHOLD` spawned a job every few marks on a
    /// wide record graph: bounding it cut a synthetic Throughput run's explicit full
    /// collections from 1514 to 1283 ms with two markers and from 690 to 617 ms with four
    /// (4-vCPU Linux x86_64).
    workers: usize,
}

impl<'scope> ParallelRound<'scope> {
    /// Marks from `work` until it is empty, splitting half of it off for an idle worker when
    /// it grows past `PARALLEL_MARK_SPLIT_THRESHOLD`, and hands its batch to the collector.
    fn visit(self, scope: &Scope<'scope>, mut work: Vec<Value>) {
        let mut batch = ParallelMarkBatch::default();
        #[cfg(feature = "profile-aggregate")]
        {
            batch.max_worklist = work.len();
        }
        let mut last_proto = PushedProtos::default();
        while let Some(value) = work.pop() {
            #[cfg(feature = "profile-aggregate")]
            {
                batch.work_items += 1;
            }
            let mut visit = Visit {
                work: &mut work,
                batch: &mut batch,
                object_roots: self.object_roots,
                trace_kind: self.trace_kind,
                last_proto: &mut last_proto,
            };
            self.view.mark_value(value, &mut visit);
            #[cfg(feature = "profile-aggregate")]
            {
                batch.max_worklist = batch.max_worklist.max(work.len());
            }
            self.split_off_work(scope, &mut work);
        }
        self.batches
            .lock()
            .expect("parallel GC mark output mutex poisoned")
            .push(batch);
    }

    /// Hands the upper half of `work` to an idle worker once it has grown past the split
    /// threshold and fewer stacks than `workers` are waiting.
    fn split_off_work(self, scope: &Scope<'scope>, work: &mut Vec<Value>) {
        if work.len() > PARALLEL_MARK_SPLIT_THRESHOLD
            && self.waiting.load(Ordering::Relaxed) < self.workers
        {
            self.waiting.fetch_add(1, Ordering::Relaxed);
            let spawned = work.split_off(work.len() / SPLIT_DIVISOR);
            scope.spawn(move |scope| {
                self.waiting.fetch_sub(1, Ordering::Relaxed);
                self.visit(scope, spawned);
            });
        }
    }
}

impl Heap {
    /// Marks `initial_work` on the parallel pool as one round, and returns the batches its
    /// workers left for the collector.
    pub(super) fn run_parallel_round(
        &mut self,
        parallel: ParallelMark<'_>,
        initial_work: Vec<Value>,
        ephemerons: &mut weak::EphemeronWork,
        trace_kind: GcTraceKind,
        environments: &mut EnvironmentTrace<'_>,
    ) -> Vec<ParallelMarkBatch> {
        let batches = Mutex::new(Vec::new());
        let waiting = AtomicUsize::new(0);
        let round = ParallelRound {
            view: ParallelMarkView::new(
                self,
                ephemerons,
                environments.reads_closures(),
                environments.projection_function(),
            ),
            batches: &batches,
            object_roots: parallel.object_roots,
            trace_kind,
            waiting: &waiting,
            workers: parallel.pool.current_num_threads(),
        };
        // The collector marks the round's first stack itself, then waits for the workers.
        parallel
            .pool
            .in_place_scope(|scope| round.visit(scope, initial_work));
        batches
            .into_inner()
            .expect("parallel GC mark output mutex poisoned")
    }
}
