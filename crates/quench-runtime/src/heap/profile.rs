use super::*;

impl Heap {
    #[cfg(feature = "profile-memory")]
    pub(super) fn profile_allocation(&mut self, identity: Value) {
        if self.profile_direct_allocation(identity) {
            return;
        }
        let index = identity
            .legacy_heap_index()
            .expect("legacy allocation has a slot index") as usize;
        let cell = self
            .slots
            .get_mut(index)
            .and_then(|slot| slot.cell.as_ref())
            .expect("allocated slot contains its Cell");
        let object_slots = cell
            .object()
            .map(|object| self.properties.len(object.properties()));
        self.memory_profile.allocated(identity, cell, object_slots);
    }
    /// Profiles an allocation that lives in a direct record space; false for a legacy slot.
    #[cfg(feature = "profile-memory")]
    pub(super) fn profile_direct_allocation(&mut self, identity: Value) -> bool {
        self.profile_direct_object_records(identity) || self.profile_direct_other_records(identity)
    }
    #[cfg(feature = "profile-memory")]
    pub(super) fn profile_direct_object_records(&mut self, identity: Value) -> bool {
        if let Some(record_id) = identity.direct_object_index() {
            // SAFETY: called immediately after insertion into the direct space.
            let object = unsafe { self.object_records.get_live(record_id) };
            self.memory_profile.allocated_object(
                identity,
                object,
                self.properties.len(object.properties()),
            );
            return true;
        }
        if let Some(record_id) = identity.direct_array_index() {
            // SAFETY: profile runs immediately after inserting this array.
            let array = unsafe { self.array_records.get_live(record_id) };
            self.memory_profile.allocated_array(
                identity,
                array,
                self.properties.len(array.properties()),
            );
            return true;
        }
        self.profile_direct_function_like_records(identity)
    }

    /// Profiles a direct function, promise or iterator record: each holds an `object` whose
    /// properties its slots count.
    #[cfg(feature = "profile-memory")]
    fn profile_direct_function_like_records(&mut self, identity: Value) -> bool {
        if let Some(record_id) = identity.direct_function_index() {
            // SAFETY: profile runs immediately after inserting this function.
            let function = unsafe { self.function_records.get_live(record_id) };
            let slots = self.properties.len(function.object.properties());
            self.memory_profile
                .allocated_function(identity, function, slots);
            return true;
        }
        if let Some(record_id) = identity.direct_promise_index() {
            // SAFETY: profile runs immediately after inserting this promise.
            let promise = unsafe { self.promise_records.get_live(record_id) };
            let slots = self.properties.len(promise.object.properties());
            self.memory_profile
                .allocated_promise(identity, promise, slots);
            return true;
        }
        if let Some(record_id) = identity.direct_iterator_index() {
            // SAFETY: profile runs immediately after inserting this iterator.
            let iterator = unsafe { self.iterator_records.get_live(record_id) };
            let slots = self.properties.len(iterator.object.properties());
            self.memory_profile
                .allocated_iterator(identity, iterator, slots);
            return true;
        }
        false
    }
    #[cfg(feature = "profile-memory")]
    pub(super) fn profile_direct_other_records(&mut self, identity: Value) -> bool {
        if let Some(record_id) = identity.direct_symbol_index() {
            // SAFETY: profile runs immediately after inserting this symbol.
            let symbol = unsafe { self.symbol_records.get_live(record_id) };
            self.memory_profile.allocated_symbol(identity, symbol);
            return true;
        }
        if let Some(record_id) = identity.direct_wasm_gc_index() {
            // SAFETY: profile runs immediately after inserting this Wasm GC object.
            let record = unsafe { self.wasm_gc_records.get_live(record_id) };
            self.memory_profile.allocated_wasm_gc(identity, record);
            return true;
        }
        if let Some(record_id) = identity.direct_collection_index() {
            // SAFETY: profile runs immediately after inserting this collection.
            let collection = unsafe { self.collection_records.get_live(record_id) };
            let slots = self.properties.len(collection.object.properties());
            self.memory_profile
                .allocated_collection(identity, collection, slots);
            return true;
        }
        false
    }
}
