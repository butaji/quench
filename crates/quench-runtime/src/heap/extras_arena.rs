//! Object extras in a side arena: the head of an object's extras as a `Relocatable` record, named
//! by `ArenaId`, and the rare extras (Strings, Arcs and the like, which cannot be relocated yet) in
//! a slab beside it. A record holds no process address: `elements` is an ElementRun id and `rare`
//! an index into `RareTable`, with `NO_PART` for none.

use super::cell::RareExtras;
use super::side_arena::{ArenaId, ArenaReader, NO_PART, Relocatable, SideArena};
use crate::value::Value;
use crate::value_vec::INLINE_PROPERTY_COUNT;

/// An object's extras head as a side arena record: the fields of `ObjectExtrasHead` in the same
/// order, with the element backing as an id and the rare extras as an index into `RareTable`.
#[repr(C)]
pub struct ExtrasRecord {
    /// The object's inline property values, undefined until the object moves its own in.
    pub(crate) inline_properties: [Value; INLINE_PROPERTY_COUNT],
    /// An array's storage position.
    pub(crate) arena_start: u32,
    /// The object's indexed store, as an ElementRun id (`EMPTY_RUN` for none).
    pub(crate) elements: u32,
    /// What has been recorded about the object's properties (`ElementFacts`).
    pub(crate) element_facts: u8,
    /// Zeroed padding up to the record's alignment, so `image()` never reads uninitialised bytes.
    pub(crate) pad: [u8; 3],
    /// The index of the record's `RareExtras` in `RareTable` (`NO_PART` for none).
    pub(crate) rare: u32,
}

// SAFETY: the fields are `Value` words (which name heap slots by index), integers and ids; none
// holds an address, and every bit pattern is a valid record.
unsafe impl Relocatable for ExtrasRecord {}

impl ExtrasRecord {
    /// A record with undefined inline values and no elements or rare extras.
    pub(crate) const EMPTY: Self = Self {
        inline_properties: [Value::UNDEFINED; INLINE_PROPERTY_COUNT],
        arena_start: 0,
        elements: super::element_arena::EMPTY_RUN.raw(),
        element_facts: 0,
        pad: [0; 3],
        rare: NO_PART,
    };
}

/// The record's layout is `staged::object_extras`, the single source the stencils share; these
/// checks keep `ExtrasRecord` equal to it.
pub(crate) use crate::staged::object_extras::{
    RECORD_ARENA_START_OFFSET, RECORD_ELEMENT_FACTS_OFFSET, RECORD_ELEMENTS_OFFSET,
    RECORD_INLINE_PROPERTIES_OFFSET, RECORD_RARE_OFFSET, RECORD_SIZE,
};
const _: () = assert!(std::mem::size_of::<Value>() == std::mem::size_of::<u64>());
const _: () = assert!(std::mem::align_of::<Value>() == std::mem::align_of::<u64>());
const _: () = assert!(std::mem::size_of::<ExtrasRecord>() == RECORD_SIZE);
const _: () = assert!(std::mem::align_of::<ExtrasRecord>() == crate::staged::object_extras::RECORD_ALIGN);
const _: () = assert!(RECORD_INLINE_PROPERTIES_OFFSET == std::mem::offset_of!(ExtrasRecord, inline_properties));
const _: () = assert!(RECORD_ARENA_START_OFFSET == std::mem::offset_of!(ExtrasRecord, arena_start));
const _: () = assert!(RECORD_ELEMENTS_OFFSET == std::mem::offset_of!(ExtrasRecord, elements));
const _: () = assert!(RECORD_ELEMENT_FACTS_OFFSET == std::mem::offset_of!(ExtrasRecord, element_facts));
const _: () = assert!(RECORD_RARE_OFFSET == std::mem::offset_of!(ExtrasRecord, rare));

/// The slab of `RareExtras` that a record's `rare` names. Slot 0 is never handed out, so `NO_PART`
/// means none. A released slot is reset to the default and reused before the slab grows.
pub(crate) struct RareTable {
    slots: Vec<RareExtras>,
    free: Vec<u32>,
}

impl RareTable {
    fn new() -> Self {
        Self { slots: vec![RareExtras::default()], free: Vec::new() }
    }

    /// A slot for new rare extras, its index. `None` past the index range.
    fn take(&mut self) -> Option<u32> {
        if let Some(index) = self.free.pop() {
            return Some(index);
        }
        let index = u32::try_from(self.slots.len()).ok()?;
        self.slots.push(RareExtras::default());
        Some(index)
    }

    /// Frees the slot at `index`; `NO_PART` is a no-op.
    fn release(&mut self, index: u32) {
        if index == NO_PART {
            return;
        }
        self.slots[index as usize] = RareExtras::default();
        self.free.push(index);
    }

    fn get(&self, index: u32) -> &RareExtras {
        &self.slots[index as usize]
    }

    fn get_mut(&mut self, index: u32) -> &mut RareExtras {
        &mut self.slots[index as usize]
    }
}

/// The `retired_prototypes` entry that names every prototype: a shared layout event (collection
/// freeing a prototype, shape compaction) changed what all prototypes offer.
pub(crate) const ALL_PROTOTYPES: u32 = u32::MAX;

/// Object extras records (`records`, the arena a snapshot maps) and their rare extras (`rare`), and
/// the prototype changes still to settle (`retired_prototypes`).
pub struct ExtrasArena {
    pub(super) records: SideArena<ExtrasRecord>,
    rare: RareTable,
    /// The exact shapes of the prototypes whose values were written or whose layout changed, since
    /// the Vm last settled them (`Vm::settle_prototype_writes`), or `ALL_PROTOTYPES`. Plain data: the
    /// quickened rows that rest on those shapes retire when the Vm drains it, so no row tests a watch.
    retired_prototypes: Vec<u32>,
}

/// The read-only view of extras that a parallel round or sweep shares: the record reader and the
/// rare table, both as they stand while the mutator is stopped.
#[derive(Clone, Copy)]
pub(crate) struct ExtrasReader<'a> {
    records: ArenaReader<ExtrasRecord>,
    rare: &'a RareTable,
}

// SAFETY: `RareTable` is not `Sync` only because `RareExtras` holds a `NonNull` in its `Watch`.
// A reader exists only while the mutator is stopped: no rare slot is written or freed, and the
// marker and sweep read only the Value roots and plain fields of a rare slot, never the watch's
// pointer. The records are shared through `ArenaReader`, whose own justification applies.
unsafe impl Send for ExtrasReader<'_> {}
// SAFETY: as for `Send`: the table is read-only for the round's life.
unsafe impl Sync for ExtrasReader<'_> {}

/// Reads an object's extras records and rare extras, whether through the arena or a round's reader.
pub(crate) trait ExtrasRead {
    /// The record `id` names.
    fn record(&self, id: ArenaId<ExtrasRecord>) -> &ExtrasRecord;
    /// The record's rare extras, where it has any.
    fn rare(&self, id: ArenaId<ExtrasRecord>) -> Option<&RareExtras>;
}

impl ExtrasRead for ExtrasArena {
    fn record(&self, id: ArenaId<ExtrasRecord>) -> &ExtrasRecord {
        ExtrasArena::record(self, id)
    }

    fn rare(&self, id: ArenaId<ExtrasRecord>) -> Option<&RareExtras> {
        ExtrasArena::rare(self, id)
    }
}

impl ExtrasRead for ExtrasReader<'_> {
    fn record(&self, id: ArenaId<ExtrasRecord>) -> &ExtrasRecord {
        &self.records.run(id, 1)[0]
    }

    fn rare(&self, id: ArenaId<ExtrasRecord>) -> Option<&RareExtras> {
        let index = self.record(id).rare;
        (index != NO_PART).then(|| self.rare.get(index))
    }
}
// SAFETY: as `ElementArena`: the parallel mark and sweep read the records and rare extras, and
// allocation and release change them only on the collector's thread outside those phases.
unsafe impl Sync for ExtrasArena {}

impl Default for ExtrasArena {
    /// The arena reserves address space only, as the heap's other tables do; the system refusing
    /// even the floor reservation is fatal.
    fn default() -> Self {
        Self::new().expect("the object extras arena's address space")
    }
}

impl ExtrasArena {
    /// A new arena, or `None` where the system refuses its floor reservation.
    pub(crate) fn new() -> Option<Self> {
        Some(Self { records: SideArena::new()?, rare: RareTable::new(), retired_prototypes: Vec::new() })
    }

    /// Records that the prototypes of exact shape `holder` (or every prototype, `ALL_PROTOTYPES`)
    /// changed, for the Vm to settle.
    #[inline(always)]
    pub(crate) fn push_retired_prototype(&mut self, holder: u32) {
        self.retired_prototypes.push(holder);
    }

    /// Whether a prototype change waits to be settled: the one length test a write edge makes.
    #[inline(always)]
    pub(crate) fn has_retired_prototypes(&self) -> bool {
        !self.retired_prototypes.is_empty()
    }

    /// Takes the pending prototype changes, leaving none.
    pub(crate) fn take_retired_prototypes(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.retired_prototypes)
    }

    /// A new record, `ExtrasRecord::EMPTY`. `None` past the arena's range.
    pub(crate) fn alloc(&mut self) -> Option<ArenaId<ExtrasRecord>> {
        let id = self.records.alloc(1)?;
        self.records.run_mut(id, 1)[0] = ExtrasRecord::EMPTY;
        Some(id)
    }

    /// A copy of the record `id` names: its words, and a copy of its rare extras in a rare slot of
    /// its own. `None` past the arena's range.
    pub(crate) fn duplicate(&mut self, id: ArenaId<ExtrasRecord>) -> Option<ArenaId<ExtrasRecord>> {
        let rare = self.rare(id).cloned();
        let source = self.record(id);
        let (inline_properties, arena_start, elements) =
            (source.inline_properties, source.arena_start, source.elements);
        let (element_facts, pad) = (source.element_facts, source.pad);
        let copy = self.alloc()?;
        let record = self.record_mut(copy);
        record.inline_properties = inline_properties;
        record.arena_start = arena_start;
        record.elements = elements;
        record.element_facts = element_facts;
        record.pad = pad;
        if let Some(rare) = rare {
            *self.rare_mut(copy) = rare;
        }
        Some(copy)
    }

    /// A read-only view of the arena for a round's workers (`ExtrasReader`).
    pub(crate) fn reader(&self) -> ExtrasReader<'_> {
        ExtrasReader { records: self.records.reader(), rare: &self.rare }
    }

    /// The records' base address, fixed for the arena's life: the base staged code adds `id * RECORD_SIZE` to.
    pub(crate) fn records_base(&self) -> *const ExtrasRecord {
        self.records.base_ptr()
    }

    pub(crate) fn record(&self, id: ArenaId<ExtrasRecord>) -> &ExtrasRecord {
        &self.records.run(id, 1)[0]
    }

    pub(crate) fn record_mut(&mut self, id: ArenaId<ExtrasRecord>) -> &mut ExtrasRecord {
        &mut self.records.run_mut(id, 1)[0]
    }

    /// The record's rare extras, where it has any.
    pub(crate) fn rare(&self, id: ArenaId<ExtrasRecord>) -> Option<&RareExtras> {
        let index = self.record(id).rare;
        (index != NO_PART).then(|| self.rare.get(index))
    }

    /// The record's rare extras, made empty on first use.
    pub(crate) fn rare_mut(&mut self, id: ArenaId<ExtrasRecord>) -> &mut RareExtras {
        let mut index = self.record(id).rare;
        if index == NO_PART {
            index = self.rare.take().expect("the rare extras table is full");
            self.record_mut(id).rare = index;
        }
        self.rare.get_mut(index)
    }

    /// The record's rare extras for a change, where it has any (`rare_mut` without the first use).
    pub(crate) fn rare_existing_mut(&mut self, id: ArenaId<ExtrasRecord>) -> Option<&mut RareExtras> {
        let index = self.record(id).rare;
        (index != NO_PART).then(|| self.rare.get_mut(index))
    }

    /// Frees the record and its rare extras, for reuse by `alloc`.
    pub(crate) fn release(&mut self, id: ArenaId<ExtrasRecord>) {
        let index = self.record(id).rare;
        self.rare.release(index);
        self.records.release(id, 1);
    }

    /// The rare slots, first to last, slot 0 included, for a snapshot's rare section.
    pub(crate) fn rare_slots(&self) -> &[RareExtras] {
        &self.rare.slots
    }

    /// The free rare slots, which a snapshot keeps so restored records reuse them in order.
    pub(crate) fn rare_free(&self) -> &[u32] {
        &self.rare.free
    }

    /// Rebuilds the rare table from a snapshot's slots and free list. `None` where there is no
    /// slot 0, or a free index names no slot or slot 0.
    pub(crate) fn restore_rare(&mut self, slots: Vec<RareExtras>, free: Vec<u32>) -> Option<()> {
        let count = u32::try_from(slots.len()).ok()?;
        if count == 0 || free.iter().any(|&index| index == NO_PART || index >= count) {
            return None;
        }
        self.rare = RareTable { slots, free };
        Some(())
    }
}
