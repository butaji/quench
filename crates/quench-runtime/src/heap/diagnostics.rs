use super::*;

impl Heap {
    #[cfg(feature = "profile-memory")]
    pub(crate) fn slot_slab_census(
        &self,
        page_size: Option<usize>,
    ) -> (usize, usize, usize, Option<usize>) {
        let complete_slabs = self.slots.len() / SLOTS_PER_SLAB;
        let fully_free_slabs = self
            .free_by_slab
            .iter()
            .take(complete_slabs)
            .filter(|free| free.len() == SLOTS_PER_SLAB)
            .count();
        let partial_slabs = self
            .free_by_slab
            .iter()
            .take(complete_slabs)
            .filter(|free| !free.is_empty() && free.len() < SLOTS_PER_SLAB)
            .count();
        let fully_empty_pages =
            page_size.map(|page_size| self.slots.fully_empty_page_count(page_size));
        (
            complete_slabs,
            fully_free_slabs,
            partial_slabs,
            fully_empty_pages,
        )
    }
    #[cfg(debug_assertions)]
    pub(super) fn debug_verify_full(
        &mut self,
        roots: &[Value],
        object_roots: &mut impl FnMut(GcTraceKind, Value, u32, bool, &mut Vec<Value>),
        closure_reads: Option<&dyn ClosureReadSource>,
        environment_reads: EnvironmentReads,
    ) {
        let parallel_marks = Self::snapshot_marks(&self.marks);
        let parallel_record_marks = self.snapshot_record_marks();
        #[cfg(feature = "profile-aggregate")]
        let profile = self.gc_profile;
        self.clear_all_marks();
        self.mark_sequentially(roots, object_roots, closure_reads, environment_reads);
        let sequential_marks = Self::snapshot_marks(&self.marks);
        let sequential_record_marks = self.snapshot_record_marks();
        let agree = |sequential: &[u64], collector: &[u64]| sequential == collector;
        assert!(
            agree(&sequential_marks, &parallel_marks)
                && sequential_record_marks
                    .iter()
                    .zip(&parallel_record_marks)
                    .all(|(s, c)| agree(s, c)),
            "full mark misses what the single-threaded verifier reaches"
        );
        Self::restore_marks(&self.marks, &parallel_marks);
        self.restore_record_marks(&parallel_record_marks);
        self.collection_state = CollectionState::FullMarking;
        #[cfg(feature = "profile-aggregate")]
        {
            self.gc_profile = profile;
        }
    }
    #[cfg(debug_assertions)]
    pub(super) fn debug_verify_minor(
        &mut self,
        roots: &[Value],
        old_records: &[Value],
        object_roots: &mut impl FnMut(GcTraceKind, Value, u32, bool, &mut Vec<Value>),
    ) {
        let minor_marks = Self::snapshot_marks(&self.marks);
        let minor_record_marks = self.snapshot_record_marks();
        let young: Vec<usize> = self.young.indices().collect();
        #[cfg(feature = "profile-aggregate")]
        let profile = self.gc_profile;
        self.clear_all_marks();
        let pinned_records: rustc_hash::FxHashSet<Value> = old_records.iter().copied().collect();
        let mut work = self.minor_verification_roots(roots, old_records, &young, &minor_marks);
        self.collection_state = CollectionState::FullMarking;
        let mut ephemerons = weak::EphemeronWork::default();
        self.mark_work(
            &mut work,
            object_roots,
            None,
            &mut ephemerons,
            GcTraceKind::VerifyFull,
            &mut EnvironmentTrace::new(None, EnvironmentReads::Closures),
        );
        let verified_record_marks = self.snapshot_record_marks();
        self.assert_minor_record_marks(
            &minor_record_marks,
            &verified_record_marks,
            &pinned_records,
        );
        self.restore_record_marks(&minor_record_marks);
        self.assert_minor_young_live(&young, &minor_marks);
        Self::restore_marks(&self.marks, &minor_marks);
        self.collection_state = CollectionState::MinorMarking;
        #[cfg(feature = "profile-aggregate")]
        {
            self.gc_profile = profile;
        }
    }
    /// Clears every mark word of the heap and of its record families.
    #[cfg(debug_assertions)]
    fn clear_all_marks(&mut self) {
        Self::clear_marks(&self.marks);
        for (family, _) in self.record_families_mut() {
            family.clear_marks();
        }
    }
    /// Marks the heap from `roots` with the single-threaded verifier's trace.
    #[cfg(debug_assertions)]
    fn mark_sequentially(
        &mut self,
        roots: &[Value],
        object_roots: &mut impl FnMut(GcTraceKind, Value, u32, bool, &mut Vec<Value>),
        closure_reads: Option<&dyn ClosureReadSource>,
        environment_reads: EnvironmentReads,
    ) {
        let mut work = roots.to_vec();
        let mut ephemerons = weak::EphemeronWork::default();
        self.mark_work(
            &mut work,
            object_roots,
            None,
            &mut ephemerons,
            GcTraceKind::VerifyFull,
            &mut EnvironmentTrace::new(closure_reads, environment_reads),
        );
    }
    /// The roots of a minor verification: the roots, the old records, and every marked old
    /// cell, which a minor collection pins.
    #[cfg(debug_assertions)]
    fn minor_verification_roots(
        &self,
        roots: &[Value],
        old_records: &[Value],
        young: &[usize],
        minor_marks: &[u64],
    ) -> Vec<Value> {
        let mut young_slots = crate::bitset::BitSet::new(self.slots.len());
        for index in young.iter().copied() {
            young_slots.insert(index);
        }
        let mut work = roots.to_vec();
        work.extend(self.slots.iter().enumerate().filter_map(|(index, slot)| {
            (slot.cell.is_some()
                && !young_slots.contains(index)
                && Self::marked_words(minor_marks, index))
            .then_some(Value::heap(index as u32))
        }));
        work.extend(old_records.iter().copied());
        work
    }
    /// A minor collection's record marks agree with the full mark's, where the old records are
    /// pinned.
    #[cfg(debug_assertions)]
    fn assert_minor_record_marks(
        &self,
        minor_marks: &[Vec<u64>],
        verified_marks: &[Vec<u64>],
        pinned_records: &rustc_hash::FxHashSet<Value>,
    ) {
        let marked = |marks: &[u64], id: RecordId| {
            marks[id as usize / u64::BITS as usize] & (1_u64 << (id as usize % u64::BITS as usize))
                != 0
        };
        for (((family, handle), minor), verified) in self
            .record_families()
            .into_iter()
            .zip(minor_marks)
            .zip(verified_marks)
        {
            family.for_each_live_id(&mut |id| {
                let identity = handle(id);
                assert!(
                    pinned_records.contains(&identity) || marked(minor, id) == marked(verified, id),
                    "minor collection's young records differ from a full mark with old records pinned: {identity:?}"
                );
            });
        }
    }
    /// A minor collection's young live cells agree with the full mark's, where the old cells are
    /// pinned.
    #[cfg(debug_assertions)]
    fn assert_minor_young_live(&self, young: &[usize], minor_marks: &[u64]) {
        for &index in young {
            if self.get(Value::heap(index as u32)).is_some() {
                assert_eq!(
                    Self::marked(&self.marks, index),
                    Self::marked_words(minor_marks, index),
                    "minor collection's young live set differs from a full mark with old cells pinned: {index}"
                );
            }
        }
    }
    /// Tallies the live containers for `trace_storage_census`: objects, arrays, functions,
    /// collections and environments, and the narrow forms of their values.
    pub(super) fn census_containers(&self) -> StorageCensus {
        let properties = &self.properties;
        let mut census = StorageCensus::default();
        self.object_records.for_each_live(|_, object| {
            census.objects += 1;
            census_object(properties, object, &mut census);
        });
        self.array_records.for_each_live(|_, array| {
            census.arrays += 1;
            census_object(properties, array, &mut census);
            if let Some(backing) = array.elements_if_backed() {
                census.elements.words += backing.capacity();
                census.elements.take(backing.as_slice().iter().copied());
            }
        });
        self.function_records.for_each_live(|_, function| {
            census.functions += 1;
            census_object(properties, &function.object, &mut census);
        });
        self.census_environments(&mut census);
        census.cells = self.slots.iter().filter(|slot| slot.cell.is_some()).count();
        self.collection_records.for_each_live(|_, collection| {
            census.map_bytes += collection.entries.payload_bytes();
            match &collection.entries {
                CollectionStorage::Map(entries) => {
                    census.maps.words += MAP_WORDS_PER_ENTRY * entries.capacity();
                    census
                        .maps
                        .take(entries.iter().flat_map(|(key, value)| [key, value]));
                }
                CollectionStorage::Set(entries) => {
                    census.sets.words += entries.capacity();
                    census.sets.take(entries.iter());
                }
            }
        });
        census
    }
    /// The live cells and collections by kind, with the payload each owns beyond its slot.
    pub(super) fn census_cell_kinds(
        &self,
    ) -> std::collections::BTreeMap<&'static str, (usize, usize)> {
        let mut kinds: std::collections::BTreeMap<&'static str, (usize, usize)> =
            Default::default();
        for slot in self.slots.iter() {
            let Some(cell) = slot.cell.as_ref() else {
                continue;
            };
            let kind = match cell {
                Cell::Proxy { .. } => "proxy",
                Cell::WeakMap { .. } => "weakmap",
                Cell::AccessorPair { .. } => "accessor",
                Cell::BindingReference { .. } => "binding",
                _ => "other",
            };
            let entry = kinds.entry(kind).or_default();
            entry.0 += 1;
            entry.1 += cell.payload_bytes();
        }
        self.collection_records.for_each_live(|_, collection| {
            let kind = match collection.entries {
                CollectionStorage::Map(_) => "map",
                CollectionStorage::Set(_) => "set",
            };
            let entry = kinds.entry(kind).or_default();
            entry.0 += 1;
            entry.1 += collection.entries.payload_bytes();
        });
        kinds
    }
}

/// Tallies the own-property storage of one object (an array's or a function's included):
/// its values, and whether it is narrow already, or why not.
pub(super) fn census_object(properties: &ValueArena, object: &Object, census: &mut StorageCensus) {
    let vector = object.properties();
    if vector.is_dictionary() {
        return;
    }
    let len = properties.len(vector);
    if !vector.has_inline_property_storage() {
        census.own.words += properties.capacity(vector);
    }
    if vector.is_narrow() || vector.has_inline_property_storage() {
        // Already 4 bytes a value, or in the record's own word: nothing more to save.
        census.runs_narrow += usize::from(vector.is_narrow());
        census.own.containers += 1;
        census.own.values += len;
        return;
    }
    let all_narrow = (0..len).all(|slot| {
        properties
            .get(vector, slot)
            .is_some_and(|v| v.to_narrow().is_some())
    });
    let idx = if !all_narrow {
        REASON_WIDE
    } else if properties.narrow_class_smaller(len) {
        REASON_ELIGIBLE
    } else {
        REASON_SAME_CLASS
    };
    census.reasons[idx].0 += 1;
    census.reasons[idx].1 += len;
    census
        .own
        .take((0..len).filter_map(|slot| properties.get(vector, slot)));
}
