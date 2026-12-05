//! The heap's state: the Heap struct and the sparse element table it stores.

use super::*;

#[derive(Default)]
pub struct Heap {
    pub(super) slots: SlotArena,
    pub(super) object_records: ObjectRecordSpace,
    pub(super) array_records: ArrayRecordSpace,
    pub(super) function_records: FunctionRecordSpace,
    pub(super) promise_records: PromiseRecordSpace,
    pub(super) await_records: AwaitRecordSpace,
    pub(super) iterator_records: IteratorRecordSpace,
    /// Maps and Sets: an object and its entries, with no legacy-slot form (`alloc_map`).
    pub(super) collection_records: CollectionRecordSpace,
    /// Strings: immutable leaves, never prototypes, with no legacy-slot form.
    pub(super) string_records: StringRecordSpace,
    /// Small strings (`small_strings`): ids of the string records' hole, and the texts read.
    pub(super) small_strings: small_strings::SmallStringSpace,
    pub(super) small_views: small_strings::SmallViews,
    pub(super) small_templates: small_strings::SmallTemplates,
    pub(super) string_atoms: string_atoms::StringAtoms,
    /// Wasm vectors: immutable leaves (`Heap::alloc_v128`), in a slot when this is full.
    pub(super) v128_records: V128RecordSpace,
    pub(super) environment_records: EnvironmentRecordSpace,
    /// Symbols (`alloc_symbol`): immutable leaves that hold no edges, never prototypes.
    pub(super) symbol_records: SymbolRecordSpace,
    /// Wasm GC objects (`alloc_wasm_gc`): records whose head holds the payload's address and length.
    pub(super) wasm_gc_records: WasmGcRecordSpace,
    /// Allocations per cell variant (`Cell::profile_variant_name`), finer than `CellKind`.
    #[cfg(feature = "profile-aggregate")]
    pub(super) allocated_variants: std::collections::BTreeMap<&'static str, u64>,
    pub(super) marks: Vec<AtomicU64>,
    /// The young cells that survived one minor collection (`PromotionAge::Second`), a bit per
    /// slot as in `marks`: unmarked, in `young`, freed or promoted by the next minor one. Empty
    /// until a minor collection ages a survivor; sized to `marks` by each that may.
    pub(super) aged: Vec<u64>,
    pub(super) remembered_marks: Vec<u64>,
    pub(super) remembered: Vec<u32>,
    /// Old owners that may point at what the last minor collection left young
    /// (`PromotionAge::ages`): those the barriers logged before it and those it promoted.
    /// The next minor collection logs and traces them with the barriers' own log; one not
    /// written since then points at nothing young after it, so it is not carried again.
    pub(super) carried_owners: Vec<Value>,
    /// Bytes of reclaimable programs installed since the last full collection
    /// (`charge_reclaimable_program`).
    pub(super) reclaimable_program_bytes_since_full: usize,
    /// Bytes of the reclaimable programs that stayed at the last full collection, which the
    /// next one's program growth is measured against.
    pub(super) reclaimable_program_bytes_after_full: usize,
    pub(super) young: YoungSlots,
    /// The young cells with weak entries (weak maps and sets, weak refs, finalization
    /// registries): a minor collection prunes only these and the remembered cells.
    pub(super) young_weak: Vec<u32>,
    /// Every cell with weak entries allocated since its last full collection or kept by it:
    /// a full collection prunes only these. Walking every slot to find them cost each live
    /// environment ~55 Ir per full collection (a decode and a match per slot). An index whose
    /// cell a minor collection freed may stay until then, naming whatever reused it, which
    /// the prune's match passes over.
    pub(super) weak_cells: Vec<u32>,
    pub(super) free_by_slab: Vec<FreeSlotBitmap>,
    pub(super) free_slabs: Vec<u32>,
    /// The slots of one free-list word claimed whole (`refill_bump`), which allocations take
    /// highest first, as the free list hands slots out, and the first slot of that word: claimed slots are young already, so an
    /// allocation is a bit scan. A collection hands back the unused ones first (`retire_bump`).
    pub(super) bump_bits: u64,
    pub(super) bump_base: usize,
    pub(super) free_slots: usize,  // AUDIT(TOD-2541 #71c) open work order (do it, then delete this comment; never delete it unfixed): Derive free_slots from the free bitsets, or claim and release through one transition fn; keep no second count beside them.
    pub(super) external_bytes: usize,
    /// The allocation weight charged since the heap was made or reset: one per cell or
    /// record plus its payload (`charge_allocation`). Pacing reads the weight since the last
    /// collection and since the last full one by subtracting the marks taken then.
    pub(super) allocated: usize,
    /// `allocated` when the last collection ran.
    pub(super) allocated_at_collection: usize,
    /// `allocated` when the last full collection ran.
    pub(super) allocated_at_full: usize,
    /// Payload the live and not yet swept cells and records own (`Cell::payload_bytes`):
    /// allocation and growth add it, reclamation subtracts it. Pacing measures live
    /// weight with it, in the units allocation is charged in.
    pub(super) payload_bytes: usize,
    /// Payload bytes grown since the last charge, below one allocation's weight.
    pub(super) uncharged_payload_bytes: usize,
    /// The string each one-unit ASCII text made since the last collection got
    /// (`alloc_string`): strings have no identity, so one record serves every such text, as
    /// V8's single-character string table does. A collection empties it.
    pub(super) ascii_unit_strings: Option<Box<[Value; UNIT_STRINGS]>>,
    /// What the last full collection kept, which the generational pacing grows from.
    pub(super) live_after_full: usize,  // AUDIT(TOD-2541 #71c) open work order (do it, then delete this comment; never delete it unfixed): Keep one post-sweep live record: fold live_after_full and the legacy_live alias into it; delete the overlapping baseline.
    /// What the full collection that last traced closure environments through their reads
    /// kept (`EnvironmentTrace`); `None` before one has. Slots it cleared stay cleared, so a
    /// later one finds only what was captured since: it runs again once the live set has
    /// grown by `ENVIRONMENT_TRIM_GROWTH` of that.
    pub(super) live_at_environment_trim: Option<usize>,
    /// The next collection traces the whole heap.
    pub(super) full_due: bool,
    /// Selects the pacing table (`MemoryPolicy::pacing`); reset keeps it.
    pub(super) memory_policy: MemoryPolicy,
    pub(super) pacing_state: pacing::PacingState,
    /// What the running collection's sweeps found of the aged survivors, for its pacing plan.
    pub(super) aged_fates: pacing::AgedFates,
    /// Host contexts of promises the sweep freed, for the host to release.
    pub(super) abandoned_contexts: AbandonedHostContexts,
    /// Live weight after the previous collection.
    pub(super) live_weight_after_previous: usize,
    pub(super) live_weight_after_full: usize,
    /// Record and payload bytes occupied when the current full collection started, and what
    /// the last full collection kept (`occupied_resident_bytes`).
    pub(super) resident_at_full_start: usize,
    pub(super) resident_after_full: usize,
    /// Allocation weight between the last two full collections.
    pub(super) weight_between_fulls: usize,
    /// Backing-store bytes allocated since the last collection, against its budget.
    pub(super) external_since_collection: usize,
    pub(super) external_collection_budget: usize,
    /// The slot and record property owners the last full sweep listed, which size the next
    /// sweep's lists so they do not regrow from empty (and reallocate) every collection.
    pub(super) property_owner_counts: (usize, usize),
    pub(super) old_live: usize,
    /// The `allocated` weight at which the next collection is due: the last collection's
    /// mark plus the young budget pacing planned (`set_young_budget`).
    /// Where `allocated` makes a collection due; a shared heap may move it earlier (`request_collection`).
    pub(super) collect_at: std::cell::Cell<usize>,
    pub(super) collections: u64,
    /// A process-unique id of this heap's record layout, drawn again by a snapshot restore (which resets `collections` and the record blocks): part of `native_layout_epoch`, so equal values are never another heap's or an earlier layout.
    pub(super) layout_id: u64,
    /// The prototypes `mark_prototype` marked last, most recent first, which keep their
    /// mark for life: an allocation with one of them needs no lookup. A collection may free
    /// one and reuse its handle, so each one forgets them.
    pub(super) marked_prototypes: [Option<Value>; MARKED_PROTOTYPE_WAYS],
    /// Every object ever marked as a prototype, held weakly: a collection releases the subject
    /// of each that died, which retires the proofs and cells that read it, and advances
    /// `prototype_layout_epoch` only when a dead prototype's record may be reused under a proof
    /// that names it (`retire_dead_prototypes`). Each is held with its subject in the dependency
    /// table (`Dependencies::watch`).
    pub(super) prototypes: Vec<(Value, u32)>,
    /// The proofs that rely on prototypes' layouts, each retired when one it read changes.
    pub(super) dependencies: dependencies::Dependencies,
    /// The published code whose generated code embeds heap identities, which every collection roots.
    pub(super) folded: crate::folded_roots::FoldedRegistry,
    pub(super) peak_live: usize,
    /// The last collection's emptied mark stack, the next one's root buffer: a fresh one was
    /// mapped and faulted in by every collection (dotnet-aot-wasm: 2 MB each, 95K faults).
    pub(super) mark_stack: Vec<Value>,
    pub(super) peak_survivors: usize,
    pub(super) max_threshold: usize,
    pub(super) collection_state: CollectionState,
    pub(super) properties: ValueArena,
    pub(super) roots: RootTable,
    pub(super) sparse_arrays: Option<Box<FxHashMap<Value, SparseElements>>>,
    /// The typed arrays' view records by slot (`Heap::typed_view_directory`); declared after `slots`, whose cells' records drop first.
    pub(super) typed_views: TypedViewTable,
    #[cfg(any(feature = "profile-aggregate", feature = "profile-gc-time"))]
    pub(super) gc_profile: GcProfile,
    #[cfg(feature = "profile-memory")]
    pub(super) memory_profile: memory_profile::MemoryProfile,
    /// Whether plain objects' property runs take the narrow form (`value_vec::NARROW_FORM`) at
    /// promotion and compaction: only the interpreter reads one in place, so only a run without
    /// native tiers (`Heap::set_narrow_runs`) makes them.
    pub(super) narrow_runs: bool,  // AUDIT(TOD-2541 #63a) open work order (do it, then delete this comment; never delete it unfixed): Replace this bool with a named bit of HeapFlags(u8), as AtomClass packs its bits; read it through the flag accessor.
    /// Whether a function record took a young run since the last collection
    /// (`finished_run_object`): only then does a minor sweep visit live functions to list
    /// their young survivors (`YoungOwner::Function`).
    pub(super) young_function_runs: bool,  // AUDIT(TOD-2541 #63a) open work order (do it, then delete this comment; never delete it unfixed): Replace this bool with a named bit of HeapFlags(u8), as AtomClass packs its bits; read it through the flag accessor.
    /// The least arena length since the last narrowing pass and the fulls since it: the pass
    /// reads every live run, so it reruns only once the arena grew an eighth over that low or
    /// eight fulls went by. The low, not the pass's own length, so that an arena that shrank
    /// and grows again narrows on the way back up.
    pub(super) narrow_pass: (usize, u32),
    /// Whether old records keep reference counts (`rc`, `QUENCH_DEV=rc-gc`).
    pub(super) rc_active: bool,  // AUDIT(TOD-2541 #63a) open work order (do it, then delete this comment; never delete it unfixed): Replace this bool with a named bit of HeapFlags(u8), as AtomClass packs its bits; read it through the flag accessor.
    /// Whether any store gate input is on: a concurrent cycle's snapshot barrier, reference
    /// counts, or the arena's slot observation (`Heap::refresh_store_watch`). Off, a store of a
    /// value naming no heap record passes the gate on this byte and the value's tag alone.
    pub(super) store_watched: bool,  // AUDIT(TOD-2541 #63a) open work order (do it, then delete this comment; never delete it unfixed): Replace this bool with a named bit of HeapFlags(u8), as AtomClass packs its bits; read it through the flag accessor.
    /// Old records whose count is 0, to try freeing at the next minor collection, and the
    /// ones this minor collection made candidates (`Heap::rc_pre_mark`).
    pub(super) rc_zero: Vec<Value>,
    pub(super) rc_candidates: Vec<Value>,
    /// Whether the running mark is a minor collection's under counts: the aged object and
    /// array records it marks count their children as it pushes them (`Heap::mark_value`),
    /// and are counted in `rc_counted`.
    pub(super) rc_marking: bool,  // AUDIT(TOD-2542 #71d) open work order (do it, then delete this comment; never delete it unfixed): replace this hidden bool with a MarkMode {Plain, RcCounting} parameter threaded through the mark loop.
    pub(super) rc_counted: usize,
    /// The records old as the running full collection started, per family
    /// (`Heap::rc_full_start`).
    pub(super) rc_old: Vec<Vec<u64>>,
    /// Under `QUENCH_DEV=rc-verify`, the candidates counts would have freed, kept instead
    /// until a full collection's trace checks that none is reachable.
    pub(super) rc_suspects: Vec<Value>,
    /// The last minor collection's counting (`QUENCH_TRACE=gc`): the microseconds before
    /// and after its mark, its candidates, the zero-count records it carried, its young
    /// survivors, and the candidates it freed.
    pub(super) rc_trace: [u64; 9],
    /// Bumped when counts restart (`set_rc`), which drops every pin (`rc_pin`).
    pub(super) rc_pin_epoch: u64,
    /// Marks on the parallel pool whatever the heap's size (`Heap::parallel_mark`), so unit
    /// tests reach the parallel path with small heaps.
    #[cfg(test)]
    pub(super) parallel_mark_forced: bool,
    /// The promotion age tests run minor collections at, over the policy's
    /// (`Heap::promotion_age`).
    #[cfg(any(test, feature = "test-support"))]
    pub(super) promotion_age_for_test: Option<PromotionAge>,
}

#[derive(Default)]
pub(super) struct SparseElements {
    pub(super) values: FxHashMap<usize, Value>,
    pub(super) length: usize,
}

