use super::*;

impl Heap {
    pub(crate) fn reset(&mut self) {
        self.reset_storage();
        self.reset_counters();
        self.reset_generations();
        self.reset_identities();
        self.reset_profiles();
    }
    /// Empties the slots, record spaces, caches and bump state of the discarded heap.
    pub(super) fn reset_storage(&mut self) {
        self.slots.clear();
        self.reset_record_spaces();
        self.small_views = small_strings::SmallViews::default();
        self.small_templates = small_strings::SmallTemplates::default();
        self.clear_string_atoms();
        self.marks.clear();
        self.aged.clear();
        self.free_by_slab.clear();
        self.free_slabs.clear();
        self.bump_bits = 0;
        self.free_slots = 0;
        buffer_bytes::bump_view_epoch();
    }
    /// Zeroes the byte, pacing and collection counters.
    pub(super) fn reset_counters(&mut self) {
        self.external_bytes = 0;
        self.external_since_collection = 0;
        self.external_collection_budget = self.pacing().minimum_external_budget;
        self.payload_bytes = 0;
        self.allocated = 0;
        self.allocated_at_collection = 0;
        self.allocated_at_full = 0;
        self.reclaimable_program_bytes_since_full = 0;
        self.reclaimable_program_bytes_after_full = 0;
        self.live_after_full = 0;
        self.live_at_environment_trim = None;
        self.full_due = false;
        self.pacing_state = pacing::PacingState::default();
        self.live_weight_after_previous = 0;
        self.live_weight_after_full = 0;
        self.resident_at_full_start = 0;
        self.resident_after_full = 0;
    }
    /// Clears the reference-count sets and restarts the generation and layout state.
    pub(super) fn reset_generations(&mut self) {
        self.rc_zero.clear();
        self.rc_candidates.clear();
        self.rc_suspects.clear();
        // The fresh record spaces keep counts as the old ones did.
        if self.rc_active {
            self.set_rc(true);
        }
        self.weight_between_fulls = 0;
        self.old_live = 0;
        self.collections = 0;
        self.layout_id = Self::next_layout_id();
        self.peak_live = 0;
        self.peak_survivors = 0;
        self.max_threshold = 0;
        self.set_young_budget(self.pacing().minimum_young);
        self.properties.reset();
    }
    /// Drops the remembered, root and weak sets, which name cells of the discarded heap.
    pub(super) fn reset_identities(&mut self) {
        self.remembered_marks.clear();
        self.remembered.clear();
        self.carried_owners.clear();
        self.young.clear();
        self.young_weak.clear();
        self.weak_cells.clear();
        self.roots.clear();
        // the discarded heap's identities root nothing
        self.folded = Default::default();
        self.sparse_arrays = None;
        // The shared unit strings name cells of the discarded heap.
        self.ascii_unit_strings = None;
        self.collection_state = CollectionState::Idle;
    }
    /// Restarts the GC and memory profiles when their features are on.
    pub(super) fn reset_profiles(&mut self) {
        #[cfg(any(feature = "profile-aggregate", feature = "profile-gc-time"))]
        {
            self.gc_profile = GcProfile::default();
        }
        #[cfg(feature = "profile-memory")]
        {
            self.memory_profile = memory_profile::MemoryProfile::default();
        }
    }
}
