//! The heap's part of a snapshot (`crate::snapshot`): every cell slot and record at its index,
//! the property arena and the root table. A restored heap is in the
//! state a full collection leaves: every cell and record marked (old), nothing young or
//! remembered, and pacing planned from the live count.

use super::box_slab::BoxSlab;
use super::cell::{read_promise_rare, read_rare_table, write_promise_rare, write_rare_table};
use super::slab::{read_slab, write_slab};
use super::side_arena::ArenaKind;
use super::*;
use crate::snapshot::{ArenaSection, Reader, Snap, SnapshotError, SnapshotResult, Writer};
use crate::staged::record_heads::USER_FUNCTION_CODE;
use crate::vm::activation::GeneratorRecord;
use super::cell::{IteratorKind, MAP_TAG, Native, SET_TAG};

impl Heap {
    pub(crate) fn write_snapshot(&self, writer: &mut Writer) -> SnapshotResult<()> {
        self.write_out_all_strings();
        if !self.abandoned_contexts.is_empty() {
            return Err(SnapshotError::unsupported("host contexts awaiting release"));
        }
        self.ensure_collections_settled()?;
        writer.u64s(&layouts::snapshot_rows());
        let images = [
            (ArenaKind::StringRecords, self.string_records.image_bytes()),
            (ArenaKind::ObjectRecords, self.object_records.image_bytes()),
            (ArenaKind::ArrayRecords, self.array_records.image_bytes()),
            (ArenaKind::FunctionRecords, self.function_records.image_bytes()),
            (ArenaKind::CollectionRecords, self.collection_records.image_bytes()),
        ];
        writer.arena_sections(self.side_arenas(), &images);
        write_rare_table(writer, &self.extras_arena)?;
        write_slab(writer, &self.promise_rare, write_promise_rare)?;
        writer.len(self.slots.len());
        for slot in self.slots.iter() {
            match &slot.cell {
                None => writer.bool(false),
                Some(cell) => {
                    writer.bool(true);
                    cell.write_snapshot(writer, &self.extras_arena)?;
                }
            }
        }
        // The pinned object records (`static_records`) are not written: `pin_static` runs only for a placed allocation,
        // which runs after the entry's placements are installed, and the startup snapshot is taken before that.
        self.write_object_records(writer)?;
        self.write_remaining_records(writer)?;
        self.properties.write_snapshot(writer);
        self.roots.write_snapshot(writer);
        Ok(())
    }

    /// Refuses a snapshot while a Map or Set is being walked: its entries are not at rest.
    fn ensure_collections_settled(&self) -> SnapshotResult<()> {
        let mut walked = false;
        self.collection_records
            .for_each_live(|_, collection| walked |= collection.entries().is_walked());
        if walked {
            return Err(SnapshotError::unsupported("a collection being walked"));
        }
        Ok(())
    }

    /// The object, array and function records' index (their images are sections), then the
    /// promise records, then the refusal of the families a snapshot cannot keep: suspended async
    /// functions, Wasm vectors and Wasm GC objects.
    fn write_object_records(&self, writer: &mut Writer) -> SnapshotResult<()> {
        let extras = &self.extras_arena;
        write_image_index(writer, &self.object_records);
        write_image_index(writer, &self.array_records);
        write_image_index(writer, &self.function_records);
        write_records(writer, &self.promise_records, |writer, record| {
            record.write_snapshot(writer, extras)
        })?;
        if self.await_records.live_count() != 0 {
            return Err(SnapshotError::unsupported("a suspended async function"));
        }
        if self.v128_records.live_count() != 0 {
            return Err(SnapshotError::unsupported("a Wasm vector"));
        }
        if self.wasm_gc_records.live_count() != 0 {
            return Err(SnapshotError::unsupported("WebAssembly"));
        }
        Ok(())
    }

    /// The iterator, collection, environment, symbol and string records, in the order
    /// `read_record_spaces` reads them.
    fn write_remaining_records(&self, writer: &mut Writer) -> SnapshotResult<()> {
        let extras = &self.extras_arena;
        // The slabs of the iterators' helper states and generator records come first: the
        // iterator records name them by id.
        self.iterator_helpers
            .write_snapshot(writer, |writer, helper| helper.snap(writer))?;
        self.generators
            .write_snapshot(writer, |writer, record| record.snap(writer))?;
        write_records(writer, &self.iterator_records, |writer, record| {
            record.write_snapshot(writer, extras)
        })?;
        write_image_index(writer, &self.collection_records);
        write_records(writer, &self.environment_records, |writer, record| {
            record.write_snapshot(writer, extras)
        })?;
        write_records(writer, &self.symbol_records, |writer, record| {
            record.write_snapshot(writer, extras)
        })?;
        write_image_index(writer, &self.string_records);
        // Every small string was written out above: each is kept as its text.
        write_records(writer, &self.small_strings, |writer, record| {
            let _: () = record.written_text().write_snapshot(writer);
            Ok(())
        })?;
        Ok(())
    }

    /// A snapshot keeps no policy: the restored heap paces under the restoring runtime's.
    pub(crate) fn read_snapshot(
        reader: &mut Reader<'_>,
        policy: super::MemoryPolicy,
    ) -> SnapshotResult<Self> {
        let mut heap = Self::new();
        heap.set_memory_policy(policy);
        // The layouts come first: every record below names its layout id.
        read_layout_rows(reader)?;
        let mut sections = reader.read_arena_sections()?;
        let images = RecordSections::take(&mut sections)?;
        heap.map_side_arenas(reader, sections)?;
        read_rare_table(reader, &mut heap.extras_arena)?;
        heap.promise_rare = read_slab(reader, read_promise_rare, "promise rare parts")?;
        let slots = reader.len()?;
        for index in 0..slots {
            Self::read_slot(&mut heap, reader, index)?;
        }
        Self::read_record_spaces(&mut heap, reader, &images)?;
        heap.properties = crate::value_vec::ValueArena::read_snapshot(reader)?;
        heap.refresh_store_watch();
        heap.roots = root::RootTable::read_snapshot(reader)?;
        validate_restored_codes(&heap)?;
        heap.settle_restored_pacing();
        heap.register_restored_prototypes();
        Ok(heap)
    }

    /// Maps each side arena's section over its arena (`ArenaImage::restore_image`). Nothing in a
    /// section is decoded. Every arena of the heap takes exactly one section, and every section
    /// names an arena of the heap.
    fn map_side_arenas(
        &mut self,
        reader: &Reader<'_>,
        mut sections: Vec<ArenaSection>,
    ) -> SnapshotResult<()> {
        let mut mapped = 0;
        for (kind, arena) in self.side_arenas_mut() {
            let section = sections
                .iter_mut()
                .find(|section| section.kind == kind)
                .ok_or_else(|| SnapshotError("snapshot lacks a side arena".into()))?;
            let pages = reader.section_pages(section)?;
            let free = std::mem::take(&mut section.free);
            arena
                .restore_image(pages, free)
                .ok_or_else(|| SnapshotError("snapshot side arena does not fit".into()))?;
            mapped += 1;
        }
        (mapped == sections.len())
            .then_some(())
            .ok_or_else(|| SnapshotError("snapshot names a side arena this heap lacks".into()))
    }

    /// Restores one slot: its cell, and the marks and free bitmap that name it.
    fn read_slot(heap: &mut Self, reader: &mut Reader<'_>, index: usize) -> SnapshotResult<()> {
        let cell = if reader.bool()? {
            Some(Cell::read_snapshot(reader)?)
        } else {
            None
        };
        let live = cell.is_some();
        if cell.as_ref().is_some_and(Cell::has_weak_entries) {
            heap.weak_cells.push(index as u32);
        }
        heap.slots.push(Slot { cell });
        let (word, bit) = slot_bit(index);
        if word == heap.marks.len() {
            heap.marks.push(AtomicU64::new(0));
        }
        let slab = index / SLOTS_PER_SLAB;
        if heap.free_by_slab.len() == slab {
            heap.free_by_slab.push(FreeSlotBitmap::default());
        }
        if live {
            // Restoration owns the heap exclusively; parallel marking begins
            // only after publication. No atomic read-modify-write is needed.
            *heap.marks[word].get_mut() |= bit;
        } else {
            if heap.free_by_slab[slab].is_empty() {
                heap.free_slabs.push(slab as u32);
            }
            heap.free_by_slab[slab].insert(index % SLOTS_PER_SLAB);
            super::buffer_bytes::bump_view_epoch();
        }
        Ok(())
    }

    /// Restores every record space in the order `write_snapshot` wrote them.
    fn read_record_spaces(
        heap: &mut Self,
        reader: &mut Reader<'_>,
        images: &RecordSections,
    ) -> SnapshotResult<()> {
        read_image_index(reader, &mut heap.object_records, &images.objects)?;
        read_image_index(reader, &mut heap.array_records, &images.arrays)?;
        read_image_index(reader, &mut heap.function_records, &images.functions)?;
        let promise_rare = &heap.promise_rare;
        read_records(reader, &mut heap.promise_records, |reader| {
            PromiseCell::read_snapshot(reader, promise_rare)
        })?;
        heap.iterator_helpers = BoxSlab::read_snapshot(reader, |reader| {
            <IteratorHelper as Snap>::unsnap(reader)
        })?;
        heap.generators = BoxSlab::read_snapshot(reader, |reader| {
            <GeneratorRecord as Snap>::unsnap(reader)
        })?;
        read_records(
            reader,
            &mut heap.iterator_records,
            IteratorRecord::read_snapshot,
        )?;
        read_image_index(reader, &mut heap.collection_records, &images.collections)?;
        read_records(
            reader,
            &mut heap.environment_records,
            EnvironmentRecord::read_snapshot,
        )?;
        read_records(reader, &mut heap.symbol_records, SymbolData::read_snapshot)?;
        heap.string_parts.get_mut().clear();
        read_image_index(reader, &mut heap.string_records, &images.strings)?;
        read_records(reader, &mut heap.small_strings, |reader| {
            Ok(small_strings::SmallParts::written(JsString::read_snapshot(
                reader,
            )?))
        })?;
        Ok(())
    }

    /// Registers every restored prototype with a subject of its own (a snapshot keeps no
    /// watches), so the registry knows all prototypes again: a collection then retires the
    /// prototype proofs only when a prototype dies, instead of at every collection.
    fn register_restored_prototypes(&mut self) {
        let mut prototypes = Vec::new();
        self.push_record_prototypes(&mut prototypes);
        self.push_cell_prototypes(&mut prototypes);
        let mut known = Vec::with_capacity(prototypes.len());
        for prototype in prototypes {
            let watch = self.dependencies.watch();
            let subject = watch.subject().expect("a new watch names its subject");
            let (object, extras) = self
                .prototype_object_mut(prototype)
                .expect("a restored prototype");
            object.watch_as(extras, watch);
            known.push((prototype, subject));
        }
        self.prototypes = known;
    }

    /// Pushes the prototypes among the restored records, family by family.
    fn push_record_prototypes(&self, prototypes: &mut Vec<Value>) {
        let extras = &self.extras_arena;
        self.object_records.for_each_live(|id, object| {
            if object.was_used_as_prototype(extras) {
                prototypes.push(Value::direct_object(id));
            }
        });
        self.array_records.for_each_live(|id, array| {
            if array.was_used_as_prototype(extras) {
                prototypes.push(Value::direct_array(id));
            }
        });
        self.function_records.for_each_live(|id, function| {
            if function.object.was_used_as_prototype(extras) {
                prototypes.push(Value::direct_function(id));
            }
        });
        self.promise_records.for_each_live(|id, promise| {
            if promise.object.was_used_as_prototype(extras) {
                prototypes.push(Value::direct_promise(id));
            }
        });
        self.iterator_records.for_each_live(|id, iterator| {
            if iterator.object.was_used_as_prototype(extras) {
                prototypes.push(Value::direct_iterator(id));
            }
        });
        self.collection_records.for_each_live(|id, collection| {
            if collection.object.was_used_as_prototype(extras) {
                prototypes.push(Value::direct_collection(id));
            }
        });
    }

    /// Pushes the prototypes among the restored legacy cells.
    fn push_cell_prototypes(&self, prototypes: &mut Vec<Value>) {
        let extras = &self.extras_arena;
        for (index, slot) in self.slots.iter().enumerate() {
            if slot
                .cell
                .as_ref()
                .and_then(Cell::object)
                .is_some_and(|object| object.was_used_as_prototype(extras))
            {
                prototypes.push(Value::heap(index as u32));
            }
        }
    }

    /// The payload a full sweep that keeps every restored cell and record counts: the families
    /// its survivors are summed over (`sweep_all_slots`, `sweep_collections`,
    /// `list_surviving_array`, `StoppedStringSweep`), each read through the accessor it uses.
    fn live_payload_bytes(&mut self) -> usize {
        let mut payload = 0;
        self.for_each_cell(|cell| payload += cell.payload_bytes());
        self.array_records.for_each_live(|_, array| {
            payload += external::array_payload_bytes(array, &self.extras_arena, &self.element_arena)
        });
        self.collection_records
            .for_each_live(|_, collection| payload += collection.payload_bytes());
        self.string_records
            .for_each_live(|_, record| payload += record.payload_bytes());
        self.small_strings
            .for_each_live(|_, record| payload += record.text_bytes());
        payload
    }

    /// Plans pacing as a full collection that kept everything restored would.
    fn settle_restored_pacing(&mut self) {
        self.payload_bytes = self.live_payload_bytes();
        let legacy_live = self.occupied_slots();
        let live = legacy_live + self.live_records();
        self.old_live = legacy_live;
        self.live_after_full = live;
        let live_weight = live + self.payload_bytes / payload_unit();
        self.live_weight_after_previous = live_weight;
        self.live_weight_after_full = live_weight;
        self.set_young_budget(self.pacing().young_budget(live));
        self.full_due = false;
    }

    /// The parts of a host-held root a snapshot keeps (`RootTable::snapshot_root`).
    pub(crate) fn snapshot_root(&self, root: RootId) -> Option<(u32, u32)> {
        self.roots.snapshot_root(root)
    }

    /// The handle a restored heap gives a root `snapshot_root` kept.
    pub(crate) fn restored_root(&self, slot: u32, generation: u32) -> Option<RootId> {
        self.roots.restored_root(slot, generation)
    }
}

/// The layout rows a snapshot keeps: each interned layout's header word, in id order. They come
/// before the arena table, so `install_rows` runs before any record is read.
fn read_layout_rows(reader: &mut Reader<'_>) -> SnapshotResult<()> {
    let count = reader.len()?;
    let mut rows = Vec::new();
    for _ in 0..count {
        rows.push(reader.u64()?);
    }
    layouts::install_rows(&rows).ok_or_else(|| {
        SnapshotError("snapshot object layouts conflict with this process".into())
    })
}

/// Checks, at the edge of a restore, that every live function, iterator and collection record holds
/// codes the runtime decodes: a function's kind code is a native's or the user code, an iterator's
/// kind is an `IteratorKind`, and a collection's tag is a Map's or a Set's. The core reads these codes
/// as valid after this, so a restored heap whose codes fail is refused here, not decoded later.
fn validate_restored_codes(heap: &Heap) -> SnapshotResult<()> {
    let mut invalid: Option<&'static str> = None;
    heap.array_records.for_each_live(|_, array| {
        if !array.has_array_flag() {
            invalid = invalid.or(Some("snapshot array without its array flag"));
        }
    });
    heap.function_records.for_each_live(|_, function| {
        let code = function.kind.code;
        if code != USER_FUNCTION_CODE && Native::from_code(code).is_none() {
            invalid = invalid.or(Some("snapshot function kind code does not decode"));
        }
    });
    heap.iterator_records.for_each_live(|_, iterator| {
        if IteratorKind::from_code(iterator.kind).is_none() {
            invalid = invalid.or(Some("snapshot iterator kind code does not decode"));
        }
    });
    heap.collection_records.for_each_live(|_, collection| {
        if collection.tag != MAP_TAG && collection.tag != SET_TAG {
            invalid = invalid.or(Some("snapshot collection tag does not decode"));
        }
    });
    match invalid {
        Some(message) => Err(SnapshotError(message.into())),
        None => Ok(()),
    }
}

/// Takes the section of `kind` out of the table.
fn take_section(sections: &mut Vec<ArenaSection>, kind: ArenaKind) -> SnapshotResult<ArenaSection> {
    let at = sections
        .iter()
        .position(|section| section.kind == kind)
        .ok_or_else(|| SnapshotError("snapshot lacks a record section".into()))?;
    Ok(sections.swap_remove(at))
}

/// The image sections of the record spaces, taken out of the arena table before the side arenas
/// map theirs (`map_side_arenas` takes what is left).
struct RecordSections {
    strings: ArenaSection,
    objects: ArenaSection,
    arrays: ArenaSection,
    functions: ArenaSection,
    collections: ArenaSection,
}

impl RecordSections {
    fn take(sections: &mut Vec<ArenaSection>) -> SnapshotResult<Self> {
        Ok(Self {
            strings: take_section(sections, ArenaKind::StringRecords)?,
            objects: take_section(sections, ArenaKind::ObjectRecords)?,
            arrays: take_section(sections, ArenaKind::ArrayRecords)?,
            functions: take_section(sections, ArenaKind::FunctionRecords)?,
            collections: take_section(sections, ArenaKind::CollectionRecords)?,
        })
    }
}

/// The high water mark and live bitmap of a record image, written beside its section.
fn write_image_index<T: super::side_arena::Relocatable, const CAPACITY: usize, const HOLE: usize>(
    writer: &mut Writer,
    space: &records::RecordSpace<T, CAPACITY, HOLE>,
) {
    writer.u32(space.high_water_id());
    writer.u64s(&space.live_bitmap());
}

/// Restores a record space from its image section and the index `write_image_index` wrote.
fn read_image_index<T: super::side_arena::Relocatable, const CAPACITY: usize, const HOLE: usize>(
    reader: &mut Reader<'_>,
    space: &mut records::RecordSpace<T, CAPACITY, HOLE>,
    images: &ArenaSection,
) -> SnapshotResult<()> {
    let pages = reader.section_pages(images)?;
    let high_water = reader.u32()?;
    let words = reader.len()?;
    let mut live = Vec::new();
    for _ in 0..words {
        live.push(reader.u64()?);
    }
    space
        .restore_image(pages, high_water, &live)
        .ok_or_else(|| SnapshotError("snapshot records do not fit their space".into()))
}

fn write_records<T, const CAPACITY: usize, const HOLE: usize>(
    writer: &mut Writer,
    space: &records::RecordSpace<T, CAPACITY, HOLE>,
    mut write: impl FnMut(&mut Writer, &T) -> SnapshotResult<()>,
) -> SnapshotResult<()> {
    writer.len(space.initialized_count());
    let mut result = Ok(());
    space.for_each_live(|id, record| {
        if result.is_ok() {
            writer.u32(id);
            result = write(writer, record);
        }
    });
    result?;
    writer.u32(space.high_water_id());
    Ok(())
}

fn read_records<T, const CAPACITY: usize, const HOLE: usize>(
    reader: &mut Reader<'_>,
    space: &mut records::RecordSpace<T, CAPACITY, HOLE>,
    mut read: impl FnMut(&mut Reader<'_>) -> SnapshotResult<T>,
) -> SnapshotResult<()> {
    let live = reader.len()?;
    for _ in 0..live {
        let id = reader.u32()?;
        let record = read(reader)?;
        if !space.insert_snapshot(id, record) {
            return Err(SnapshotError("snapshot record out of order".into()));
        }
    }
    let _high_water = reader.u32()?;
    space.finish_snapshot_inserts();
    Ok(())
}

#[cfg(test)]
mod tests;
