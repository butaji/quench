//! The live census of the heap's records and payloads: cell counts, payload bytes and
//! property storage, read from the live values.

use super::*;

impl Heap {
    #[inline]
    pub(crate) fn collection_count(&self) -> u64 {
        self.collections
    }

    pub(crate) fn cell_counts(&self) -> [usize; CellKind::COUNT] {
        let mut counts = [0; CellKind::COUNT];
        counts[CellKind::Object as usize] = self.object_records.live_count();
        counts[CellKind::Array as usize] = self.array_records.live_count();
        counts[CellKind::Function as usize] = self.function_records.live_count();
        counts[CellKind::Object as usize] += self.promise_records.live_count();
        counts[CellKind::AwaitState as usize] = self.await_records.live_count();
        counts[CellKind::Iterator as usize] = self.iterator_records.live_count();
        counts[CellKind::Symbol as usize] = self.symbol_records.live_count();
        counts[CellKind::WasmGc as usize] = self.wasm_gc_records.live_count();
        self.collection_records
            .for_each_live(|_, collection| counts[collection.cell_kind() as usize] += 1);
        counts[CellKind::String as usize] =
            self.string_records.live_count() + self.small_strings.live_count();
        counts[CellKind::WasmV128 as usize] = self.v128_records.live_count();
        self.for_each_live_value(|identity| {
            // Every record family is counted above; only legacy slots hold a `Cell`.
            if identity.legacy_heap_index().is_none() {
                return;
            }
            let cell = self.get(identity).expect("live legacy value has a Cell");
            counts[Self::cell_kind(cell) as usize] += 1;
        });
        counts
    }

    #[inline]
    pub(crate) fn memory_profile(&self) -> &MemoryProfile {
        &self.memory_profile
    }

    pub(crate) fn live_payload_bytes(&self) -> [usize; CellKind::COUNT] {
        let mut bytes = [0; CellKind::COUNT];
        self.for_each_live_value(|identity| {
            if let Some(object) = self.object_record(identity) {
                bytes[CellKind::Object as usize] += object.allocated_extra_bytes();
            } else if let Some(array_id) = identity.direct_array_index() {
                // SAFETY: profile walks only live values.
                let array = unsafe { self.array_records.get_live(array_id) };
                bytes[CellKind::Array as usize] += array.allocated_extra_bytes()
                    + array
                        .elements_if_backed()
                        .map_or(0, |elements| elements.capacity() * size_of::<Value>());
            } else if let Some(function) = self.function(identity) {
                bytes[CellKind::Function as usize] += function.object.allocated_extra_bytes();
            } else if identity.direct_promise_index().is_some()
                && let Some(promise) = self.promise(identity)
            {
                bytes[CellKind::Object as usize] += promise.object.allocated_extra_bytes();
            } else if let Some(string) = self.string(identity) {
                bytes[CellKind::String as usize] += string.flat_unit_bytes();
            } else if let Some(symbol) = self.symbol_data(identity) {
                bytes[CellKind::Symbol as usize] += symbol
                    .description
                    .as_ref()
                    .map_or(0, |description| description.len());
            } else if let Some(cell) = self.get(identity) {
                bytes[Self::cell_kind(cell) as usize] += Self::cell_payload_bytes(cell);
            }
        });
        bytes
    }

    /// The dynamic bytes `memory_stats` reports: the records, the property arena, the values held
    /// outside the heap and the sparse elements.
    fn dynamic_bytes(&self) -> usize {
        self.properties.memory_bytes()
            + self.object_records.allocated_bytes()
            + self.array_records.allocated_bytes()
            + self.function_records.allocated_bytes()
            + self.promise_records.allocated_bytes()
            + self.await_records.allocated_bytes()
            + self.iterator_records.allocated_bytes()
            + self.collection_records.allocated_bytes()
            + self.string_records.allocated_bytes()
            + self.small_string_bytes()
            + self.v128_records.allocated_bytes()
            + self.symbol_records.allocated_bytes()
            + self.wasm_gc_records.allocated_bytes()
            + self.live_value_payload_bytes()
            + self
                .sparse_arrays
                .iter()
                .flat_map(|arrays| arrays.values())
                .map(|elements| {
                    elements.values.capacity() * (size_of::<usize>() + size_of::<Value>())
                })
                .sum::<usize>()
    }

    pub fn memory_stats(&self) -> (usize, usize, usize, usize, usize, usize, usize) {
        let dynamic = self.dynamic_bytes();
        let property = self.properties.stats();
        (
            self.slots.len()
                + self.object_records.high_water()
                + self.array_records.high_water()
                + self.function_records.high_water()
                + self.promise_records.high_water()
                + self.await_records.high_water()
                + self.iterator_records.high_water()
                + self.collection_records.high_water()
                + self.v128_records.high_water()
                + self.wasm_gc_records.high_water(),
            self.slots.capacity() * size_of::<crate::heap::Slot>(),
            self.free_by_slab.capacity() * size_of::<FreeSlotBitmap>()
                + self.free_slabs.capacity() * size_of::<u32>(),
            dynamic,
            property.0,
            property.1,
            property.2,
        )
    }

    pub(crate) fn live_property_stats(&self) -> (usize, usize) {
        let mut stats = (0, 0);
        self.for_each_live_value(|identity| {
            let Some(object) = self.object(identity) else {
                return;
            };
            let vector = self.properties.vector_stats(object.properties());
            stats.0 += vector.0;
            stats.1 += vector.1;
        });
        stats
    }

    /// Counts narrowable values in inline versus out-of-line named object properties. This
    /// profile-only scan estimates whether a compact `ValueArena` representation can repay
    /// its conversion and fallback costs on a real workload.
    pub(crate) fn live_property_narrow_stats(&self) -> (usize, usize, usize, usize) {
        let mut stats = (0, 0, 0, 0);
        self.for_each_live_value(|identity| {
            let Some(object) = self.object(identity) else {
                return;
            };
            let properties = object.properties();
            let length = self.properties.len(properties);
            if let Some(values) = object.inline_properties() {
                for value in values.iter().take(length) {
                    stats.0 += 1;
                    stats.1 += usize::from(value.to_narrow().is_some());
                }
                return;
            }
            for index in 0..length {
                let Some(value) = self.properties.get(properties, index) else {
                    continue;
                };
                stats.2 += 1;
                stats.3 += usize::from(value.to_narrow().is_some());
            }
        });
        stats
    }

    fn live_value_payload_bytes(&self) -> usize {
        let mut bytes = 0;
        self.for_each_live_value(|identity| {
            bytes += self.object_record(identity).map_or_else(
                || {
                    if let Some(array_id) = identity.direct_array_index() {
                        // SAFETY: profile walks only live values.
                        let array = unsafe { self.array_records.get_live(array_id) };
                        array.allocated_extra_bytes()
                            + array
                                .elements_if_backed()
                                .map_or(0, |elements| elements.capacity() * size_of::<Value>())
                    } else if let Some(function) = self.function(identity) {
                        function.object.allocated_extra_bytes()
                    } else if identity.direct_promise_index().is_some()
                        && let Some(promise) = self.promise(identity)
                    {
                        promise.object.allocated_extra_bytes()
                    } else if let Some(symbol) = self.symbol_data(identity) {
                        symbol
                            .description
                            .as_ref()
                            .map_or(0, |description| description.len())
                    } else {
                        self.get(identity).map_or(0, cell_bytes)
                    }
                },
                Object::allocated_extra_bytes,
            );
        });
        bytes
    }

    #[inline]
    pub(crate) fn array_element_stats(&self) -> (usize, usize) {
        let mut total = (0, 0);
        self.array_records.for_each_live(|_, array| {
            total.0 += array.element_len();
            total.1 += array
                .elements_if_backed()
                .map_or(0, |elements| elements.capacity());
        });
        total
    }

    pub(crate) fn dense_array_element_narrow_stats(&self) -> (usize, usize) {
        let mut stats = (0, 0);
        self.array_records.for_each_live(|_, array| {
            if let Some(elements) = array.elements_if_backed() {
                for value in elements.as_slice().iter() {
                    stats.0 += 1;
                    stats.1 += usize::from(value.to_narrow().is_some());
                }
            }
        });
        stats
    }
}
