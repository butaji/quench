mod cell_payload;
mod heap_stats;
mod lifetimes;
use super::{
    ArrayObject, Cell, CellKind, CollectionRecord, CollectionStorage, FreeSlotBitmap,
    FunctionRecord, Heap, IteratorRecord, Object, PromiseCell, SymbolData, WasmGcRecord,
};
use crate::value::Value;
use cell_payload::cell_bytes;
use rustc_hash::FxHashMap;
use std::collections::BTreeMap;
use std::mem::size_of;

use crate::profile::{SIZE_BUCKETS as BUCKETS, size_bucket};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) struct AllocationSite {
    pub program: u32,
    pub function: u32,
    pub pc: usize,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
struct ObjectLifetime {
    site: u32,
    kind: u8,
    allocated: u32,
    peak: u32,
    death: Option<u32>,
    checkpoint: Option<u32>,
}

pub(crate) struct MemoryProfile {
    clock: u64,
    last_collection_clock: u64,
    births: Vec<u64>,
    birth_bytes: Vec<usize>,
    birth_managed_bytes: Vec<usize>,
    kinds: Vec<u8>,
    live_counts: [u64; CellKind::COUNT],
    live_birth_bytes: [u64; CellKind::COUNT],
    peak_counts: [u64; CellKind::COUNT],
    peak_birth_bytes: [u64; CellKind::COUNT],
    allocated_counts: [u64; CellKind::COUNT],
    allocated_variant_counts: BTreeMap<&'static str, u64>,
    allocated_bytes: [u64; CellKind::COUNT],
    size_buckets: [[u64; BUCKETS]; CellKind::COUNT],
    freed_counts: [u64; CellKind::COUNT],
    freed_bytes: [u64; CellKind::COUNT],
    recently_allocated_freed_counts: [u64; CellKind::COUNT],
    recently_allocated_freed_payload_bytes: [u64; CellKind::COUNT],
    freed_managed_bytes: u64,
    recently_allocated_freed_managed_bytes: [u64; CellKind::COUNT],
    lifetime_buckets: [[u64; BUCKETS]; CellKind::COUNT],
    first_orders: [u64; CellKind::COUNT],
    last_orders: [u64; CellKind::COUNT],
    current_site: Option<AllocationSite>,
    sites: Vec<Option<AllocationSite>>,
    site_ids: FxHashMap<AllocationSite, u32>,
    object_sites: Vec<u32>,
    object_allocated_slots: Vec<u32>,
    object_peak_slots: Vec<u32>,
    object_lifetimes: FxHashMap<ObjectLifetime, u64>,
    identity_slots: FxHashMap<Value, usize>,
}
impl Default for MemoryProfile {
    fn default() -> Self {
        Self {
            clock: 0,
            last_collection_clock: 0,
            births: Vec::new(),
            birth_bytes: Vec::new(),
            birth_managed_bytes: Vec::new(),
            kinds: Vec::new(),
            live_counts: [0; CellKind::COUNT],
            live_birth_bytes: [0; CellKind::COUNT],
            peak_counts: [0; CellKind::COUNT],
            peak_birth_bytes: [0; CellKind::COUNT],
            allocated_counts: [0; CellKind::COUNT],
            allocated_variant_counts: BTreeMap::new(),
            allocated_bytes: [0; CellKind::COUNT],
            size_buckets: [[0; BUCKETS]; CellKind::COUNT],
            freed_counts: [0; CellKind::COUNT],
            freed_bytes: [0; CellKind::COUNT],
            recently_allocated_freed_counts: [0; CellKind::COUNT],
            recently_allocated_freed_payload_bytes: [0; CellKind::COUNT],
            freed_managed_bytes: 0,
            recently_allocated_freed_managed_bytes: [0; CellKind::COUNT],
            lifetime_buckets: [[0; BUCKETS]; CellKind::COUNT],
            first_orders: [0; CellKind::COUNT],
            last_orders: [0; CellKind::COUNT],
            current_site: None,
            sites: vec![None],
            site_ids: FxHashMap::default(),
            object_sites: Vec::new(),
            object_allocated_slots: Vec::new(),
            object_peak_slots: Vec::new(),
            object_lifetimes: FxHashMap::default(),
            identity_slots: FxHashMap::default(),
        }
    }
}

impl MemoryProfile {
    pub(super) fn set_allocation_site(&mut self, site: AllocationSite) {
        self.current_site = Some(site);
    }

    pub(super) fn allocated(&mut self, identity: Value, cell: &Cell, object_slots: Option<usize>) {
        self.allocated_record(
            identity,
            Heap::cell_kind(cell) as usize,
            Heap::cell_payload_bytes(cell),
            cell.profile_variant_name(),
            object_slots,
        );
    }

    pub(super) fn allocated_object(
        &mut self,
        identity: Value,
        object: &Object,
        object_slots: usize,
    ) {
        self.allocated_record(
            identity,
            CellKind::Object as usize,
            object.allocated_extra_bytes(),
            "object",
            Some(object_slots),
        );
    }

    pub(super) fn allocated_array(
        &mut self,
        identity: Value,
        array: &ArrayObject,
        object_slots: usize,
    ) {
        self.allocated_record(
            identity,
            CellKind::Array as usize,
            array.allocated_extra_bytes() + array.elements().capacity() * size_of::<Value>(),
            "array",
            Some(object_slots),
        );
    }

    fn allocated_record(
        &mut self,
        identity: Value,
        kind: usize,
        bytes: usize,
        variant_name: &'static str,
        object_slots: Option<usize>,
    ) {
        self.clock += 1;
        let index = self.births.len();
        self.ensure_slot(index);
        self.identity_slots.insert(identity, index);
        self.births[index] = self.clock;
        self.birth_bytes[index] = bytes;
        self.birth_managed_bytes[index] = bytes.saturating_add(match kind {
            kind if kind == CellKind::Object as usize => size_of::<Object>(),
            kind if kind == CellKind::Array as usize => size_of::<ArrayObject>(),
            _ => size_of::<Cell>(),
        });
        self.kinds[index] = kind as u8;
        self.live_counts[kind] += 1;
        self.live_birth_bytes[kind] += bytes as u64;
        self.allocated_counts[kind] += 1;
        *self
            .allocated_variant_counts
            .entry(variant_name)
            .or_default() += 1;
        self.allocated_bytes[kind] += bytes as u64;
        self.size_buckets[kind][size_bucket(bytes)] += 1;
        if self.first_orders[kind] == 0 {
            self.first_orders[kind] = self.clock;
        }
        self.last_orders[kind] = self.clock;
        self.record_object_birth(index, kind, object_slots);
        if self.live_counts.iter().sum::<u64>() > self.peak_counts.iter().sum() {
            self.peak_counts = self.live_counts;
            self.peak_birth_bytes = self.live_birth_bytes;
        }
    }

    pub(super) fn freed(&mut self, identity: Value, cell: &Cell, object_slots: Option<usize>) {
        let Some(index) = self.identity_slots.remove(&identity) else {
            return;
        };
        let kind = self.kinds[index] as usize;
        debug_assert_eq!(kind, Heap::cell_kind(cell) as usize);
        self.freed_record(index, kind, object_slots);
    }

    pub(super) fn allocated_function(
        &mut self,
        identity: Value,
        function: &FunctionRecord,
        object_slots: usize,
    ) {
        self.allocated_record(
            identity,
            CellKind::Function as usize,
            function.object.allocated_extra_bytes(),
            "function",
            Some(object_slots),
        );
    }

    pub(super) fn allocated_promise(
        &mut self,
        identity: Value,
        promise: &PromiseCell,
        object_slots: usize,
    ) {
        self.allocated_record(
            identity,
            CellKind::Object as usize,
            promise.object.allocated_extra_bytes(),
            "promise",
            Some(object_slots),
        );
    }

    /// A symbol record: a symbol owns no object, so no slots, and its description's bytes.
    pub(super) fn allocated_symbol(&mut self, identity: Value, symbol: &SymbolData) {
        self.allocated_record(
            identity,
            CellKind::Symbol as usize,
            symbol
                .description
                .as_ref()
                .map_or(0, |description| description.len()),
            "symbol",
            None,
        );
    }

    /// A Wasm GC object record: it owns no object slots, and its payload's bytes.
    pub(super) fn allocated_wasm_gc(&mut self, identity: Value, record: &WasmGcRecord) {
        self.allocated_record(
            identity,
            CellKind::WasmGc as usize,
            record.allocated_bytes(),
            "wasm_gc",
            None,
        );
    }

    /// A collected symbol record (`freed_record_cell`, without object slots).
    pub(super) fn freed_symbol(&mut self, identity: Value) {
        let Some(index) = self.identity_slots.remove(&identity) else {
            return;
        };
        self.freed_record(index, self.kinds[index] as usize, None);
    }

    pub(super) fn allocated_iterator(
        &mut self,
        identity: Value,
        iterator: &IteratorRecord,
        object_slots: usize,
    ) {
        self.allocated_record(
            identity,
            CellKind::Iterator as usize,
            iterator.object.allocated_extra_bytes(),
            "iterator",
            Some(object_slots),
        );
    }

    /// A collected record-space cell whose object carried `object_slots` property slots.
    pub(super) fn allocated_collection(
        &mut self,
        identity: Value,
        collection: &CollectionRecord,
        object_slots: usize,
    ) {
        let (kind, name) = match collection.entries {
            CollectionStorage::Map(_) => (CellKind::Map, "map"),
            CollectionStorage::Set(_) => (CellKind::Set, "set"),
        };
        self.allocated_record(
            identity,
            kind as usize,
            collection.object.allocated_extra_bytes(),
            name,
            Some(object_slots),
        );
    }

    pub(super) fn freed_record_cell(&mut self, identity: Value, object_slots: usize) {
        let Some(index) = self.identity_slots.remove(&identity) else {
            return;
        };
        self.freed_record(index, self.kinds[index] as usize, Some(object_slots));
    }

    fn freed_record(&mut self, index: usize, kind: usize, object_slots: Option<usize>) {
        let bytes = self.birth_bytes[index];
        let managed_bytes = self.birth_managed_bytes[index];
        self.freed_managed_bytes += managed_bytes as u64;
        if self.births[index] > self.last_collection_clock {
            self.recently_allocated_freed_counts[kind] += 1;
            self.recently_allocated_freed_payload_bytes[kind] += bytes as u64;
            self.recently_allocated_freed_managed_bytes[kind] += managed_bytes as u64;
        }
        self.live_counts[kind] -= 1;
        self.live_birth_bytes[kind] -= bytes as u64;
        self.freed_counts[kind] += 1;
        self.freed_bytes[kind] += bytes as u64;
        let lifetime = self.clock - self.births[index];
        self.lifetime_buckets[kind][size_bucket(lifetime as usize)] += 1;
        self.record_object_death(index, kind, object_slots);
    }

    pub(super) fn collection_finished(&mut self) {
        self.last_collection_clock = self.clock;
    }

    pub(super) fn object_slots_changed(&mut self, identity: Value, slots: usize) {
        let Some(index) = self.identity_slots.get(&identity).copied() else {
            return;
        };
        self.object_peak_slots[index] = self.object_peak_slots[index].max(slots as u32);
    }

    pub(crate) fn report(
        &self,
        phase: &str,
        live_counts: [usize; CellKind::COUNT],
        live_bytes: [usize; CellKind::COUNT],
        heap: &Heap,
    ) {
        let (variant_names, variant_counts) = self.variant_columns();
        eprintln!(
            "{{\"kind\":\"quench-allocation-census\",\"phase\":\"{phase}\",\"kind_names\":{:?},\"cell_variant_names\":{:?},\"cell_variant_allocated_counts\":{:?},\"bucket_max\":[0,7,15,31,63,127,255,null],\"allocation_clock\":{},\"allocated_counts\":{:?},\"allocated_birth_bytes\":{:?},\"allocation_size_buckets\":{:?},\"first_allocation_order\":{:?},\"last_allocation_order\":{:?},\"freed_counts\":{:?},\"freed_birth_bytes\":{:?},\"freed_recently_allocated_counts_by_kind\":{:?},\"freed_recently_allocated_payload_bytes_by_kind\":{:?},\"freed_managed_bytes\":{},\"freed_recently_allocated_managed_bytes_by_kind\":{:?},\"lifetime_allocation_buckets\":{:?},\"live_counts\":{:?},\"live_current_bytes\":{:?},\"peak_live_counts\":{:?},\"peak_birth_bytes\":{:?}}}",
            CellKind::NAMES,
            variant_names,
            variant_counts,
            self.clock,
            self.allocated_counts,
            self.allocated_bytes,
            self.size_buckets,
            self.first_orders,
            self.last_orders,
            self.freed_counts,
            self.freed_bytes,
            self.recently_allocated_freed_counts,
            self.recently_allocated_freed_payload_bytes,
            self.freed_managed_bytes,
            self.recently_allocated_freed_managed_bytes,
            self.lifetime_buckets,
            live_counts,
            live_bytes,
            self.peak_counts,
            self.peak_birth_bytes,
        );
        if phase == "complete" {
            self.report_object_lifetimes(phase, heap);
        }
    }

    fn variant_columns(&self) -> (Vec<&'static str>, Vec<u64>) {
        let names = self
            .allocated_variant_counts
            .keys()
            .copied()
            .collect::<Vec<_>>();
        let counts = self
            .allocated_variant_counts
            .values()
            .copied()
            .collect::<Vec<_>>();
        (names, counts)
    }

    fn ensure_slot(&mut self, index: usize) {
        let len = index + 1;
        self.births.resize(len.max(self.births.len()), 0);
        self.birth_bytes.resize(len.max(self.birth_bytes.len()), 0);
        self.birth_managed_bytes
            .resize(len.max(self.birth_managed_bytes.len()), 0);
        self.kinds.resize(len.max(self.kinds.len()), 0);
        self.object_sites
            .resize(len.max(self.object_sites.len()), 0);
        self.object_allocated_slots
            .resize(len.max(self.object_allocated_slots.len()), 0);
        self.object_peak_slots
            .resize(len.max(self.object_peak_slots.len()), 0);
    }

    fn record_object_birth(&mut self, index: usize, kind: usize, slots: Option<usize>) {
        let Some(slots) = slots else {
            return;
        };
        self.object_sites[index] = self.site_id(self.current_site);
        self.object_allocated_slots[index] = slots as u32;
        self.object_peak_slots[index] = slots as u32;
        debug_assert!(kind < CellKind::COUNT);
    }

    fn record_object_death(&mut self, index: usize, kind: usize, slots: Option<usize>) {
        let Some(slots) = slots else {
            return;
        };
        let lifetime = ObjectLifetime {
            site: self.object_sites[index],
            kind: kind as u8,
            allocated: self.object_allocated_slots[index],
            peak: self.object_peak_slots[index],
            death: Some(slots as u32),
            checkpoint: None,
        };
        *self.object_lifetimes.entry(lifetime).or_default() += 1;
    }

    fn site_id(&mut self, site: Option<AllocationSite>) -> u32 {
        let Some(site) = site else {
            return 0;
        };
        if let Some(id) = self.site_ids.get(&site) {
            return *id;
        }
        let id = u32::try_from(self.sites.len()).expect("memory profile site table exhausted");
        self.sites.push(Some(site));
        self.site_ids.insert(site, id);
        id
    }

    pub(crate) fn memory_bytes(&self) -> usize {
        size_of::<Self>()
            + self.births.capacity() * size_of::<u64>()
            + self.birth_bytes.capacity() * size_of::<usize>()
            + self.birth_managed_bytes.capacity() * size_of::<usize>()
            + self.kinds.capacity() * size_of::<u8>()
            + self.sites.capacity() * size_of::<Option<AllocationSite>>()
            + self.site_ids.capacity() * size_of::<(AllocationSite, u32)>()
            + self.object_sites.capacity() * size_of::<u32>()
            + self.object_allocated_slots.capacity() * size_of::<u32>()
            + self.object_peak_slots.capacity() * size_of::<u32>()
            + self.object_lifetimes.capacity() * size_of::<(ObjectLifetime, u64)>()
            + self.identity_slots.capacity() * size_of::<(Value, usize)>()
    }
}

fn json_number(value: Option<impl std::fmt::Display>) -> String {
    value.map_or_else(|| "null".to_string(), |value| value.to_string())
}

#[cfg(all(test, not(feature = "profile-aggregate")))]
mod vector_census_tests {
    use super::*;

    #[test]
    fn profile_vector_counts_match_the_heap_census() {
        let mut heap = Heap::new();
        let before = heap.memory_stats();
        let vector = heap.alloc_v128([0x5a; crate::wasm::V128_BYTES]);
        assert!(vector.direct_v128_index().is_some());
        let allocated = heap.memory_stats();
        assert_eq!(allocated.0, before.0 + 1);
        assert_eq!(allocated.3 - before.3, heap.v128_records.allocated_bytes());
        heap.alloc_in_slot(Cell::WasmV128([0x66; crate::wasm::V128_BYTES]), false);
        assert_eq!(heap.cell_counts(), heap.memory_composition().cell_counts);
        assert_eq!(heap.cell_counts()[CellKind::WasmV128 as usize], 2);
        heap.collect([vector]);
        assert_eq!(heap.cell_counts(), heap.memory_composition().cell_counts);
        assert_eq!(heap.cell_counts()[CellKind::WasmV128 as usize], 1);
        heap.collect([]);
        assert_eq!(heap.cell_counts()[CellKind::WasmV128 as usize], 0);
    }
}
