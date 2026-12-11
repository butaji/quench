//! The VM's call and construction targets (`CallState`).

use super::*;

/// Call and construction targets and the receiver layouts constructions learn.
#[quench_macros::test_visible]
pub struct CallState {
    /// The native whose fast in-place body a dispatcher tried and declined on the call that is
    /// about to reach its general native, so that native skips that body (the one-shot flag is
    /// taken at each such native's entry, and cleared at each dispatcher attempt).
    pub declined_fast: Option<Native>,
    /// The index a declined `indexOf` or `includes` dense walk stopped at (`Err(Some(index))` of
    /// `dense_search_resume`), recorded with `declined_fast` naming that native and taken with it
    /// by the general native, which resumes its steps there instead of rescanning the prefix.
    pub declined_resume: Option<usize>,
    pub targets: lazy_table::LazyTable<InLoopCallTarget, CALL_TARGET_CACHE_SIZE>,
    pub(super) construct_targets: lazy_table::LazyEntries<ConstructTarget, CALL_TARGET_CACHE_SIZE>,
    pub frameless: crate::vm::engine_types::CalleeAdmissions,
    /// The parts of a recorded closure that depend on its function and realm alone
    /// (`construction::ClosureTemplate`); derived from shapes, so field-cache invalidation
    /// clears it.
    pub(super) closure_templates:
        lazy_table::LazyEntries<Option<construction::ClosureTemplate>, CLOSURE_TEMPLATES>,
    /// Recent capture walks (`Vm::walked_capture_slots`), direct-mapped by start environment
    /// and depth.
    pub(super) capture_walks: lazy_table::LazyEntries<CaptureWalk, CAPTURE_WALKS>,
    /// `Vm::constructed_shape` answers; cleared by every collection.
    pub(super) constructed_shapes:
        [provenance::ConstructedShape; provenance::CONSTRUCTED_SHAPE_ENTRIES],
    /// `Vm::preshape_receiver` answers: the constant or declared layout a construction
    /// allocates its receiver in; cleared by every collection and with the heap.
    pub(super) preshaped_receivers: lazy_table::LazyEntries<
        preshaped_receiver::PreshapedReceiver,
        { preshaped_receiver::PRESHAPED_RECEIVER_ENTRIES },
    >,
    /// What constructions' receivers reach, per `new.target` (`Vm::preshape_receiver`'s slack
    /// tracking); kept across collections, which restart its sampling.
    pub(super) learned_receivers: lazy_table::LazyEntries<
        preshaped_receiver::LearnedReceiver,
        { preshaped_receiver::LEARNED_RECEIVER_ENTRIES },
    >,
    /// Per learned entry, the watch its allocation edge holds (`Vm::edge_receiver`); forgotten
    /// by every collection, and allocated lazily when the first edge is learned.
    pub(super) receiver_edges: Option<
        Box<[Option<crate::heap::PrototypeValueWatch>; preshaped_receiver::LEARNED_RECEIVER_ENTRIES]>,
    >,
    // Weak identities; captured environments remain authoritative in function cells.
    pub(super) function_values: function_cache::FunctionValues,
    pub construct_target: Option<ConstructionTarget>,
    /// Trailing values (`[1..]`) for a multi-return call or resumption; empty when `<= 1` returns.
    pub extra_returns: Vec<Value>,
    /// Total count produced by the last multi-return call (`1` for ordinary single returns).
    pub last_return_count: u32,
    /// Monotonic generation bumped on every explicit multi-return write or clear.
    pub return_gen: u64,
    /// Stackful coroutine execution state (`Cell::Coroutine` frames and yield capture).
    pub(in crate::vm) coroutines: coroutine::CoroutineRuntime,
}

impl CallState {
    /// The state of a VM just made.
    pub(super) fn new() -> Self {
        Self {
            declined_fast: None,
            declined_resume: None,
            targets: lazy_table::LazyTable::new(&NO_CALL_TARGETS),
            construct_targets: lazy_table::LazyEntries::new(super::EMPTY_CONSTRUCT_TARGET),
            frameless: Default::default(),
            closure_templates: lazy_table::LazyEntries::new(None),
            capture_walks: lazy_table::LazyEntries::new(CaptureWalk::EMPTY),
            constructed_shapes: [provenance::ConstructedShape::EMPTY;
                provenance::CONSTRUCTED_SHAPE_ENTRIES],
            preshaped_receivers: lazy_table::LazyEntries::new(
                preshaped_receiver::PreshapedReceiver::EMPTY,
            ),
            learned_receivers: lazy_table::LazyEntries::new(
                preshaped_receiver::LearnedReceiver::EMPTY,
            ),
            receiver_edges: None,
            function_values: Default::default(),
            construct_target: None,
            extra_returns: Vec::new(),
            last_return_count: 1,
            return_gen: 0,
            coroutines: coroutine::CoroutineRuntime::new(),
        }
    }

    pub(super) fn receiver_edge_empty(&self, index: usize) -> bool {
        self.receiver_edges
            .as_ref()
            .is_none_or(|edges| edges[index].is_none())
    }

    pub(super) fn clear_receiver_edge(&mut self, index: usize) {
        if let Some(edges) = self.receiver_edges.as_deref_mut() {
            edges[index] = None;
        }
    }
}
