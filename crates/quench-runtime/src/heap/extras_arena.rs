//! Object extras in a side arena: the head of an object's extras as a `Relocatable` record, named
//! by `ArenaId`, and the rare extras (Strings, Arcs and the like, which cannot be relocated yet) in
//! a slab beside it. A record holds no process address: `elements` is an ElementRun id and `rare`
//! an index into `RareTable`, with `NO_PART` for none.

use super::cell::RareExtras;
use super::side_arena::{ArenaId, NO_PART, Relocatable, SideArena};
use crate::value::Value;
use crate::value_vec::INLINE_PROPERTY_COUNT;

/// An object's extras head as a side arena record: the fields of `ObjectExtrasHead` in the same
/// order, with the element backing as an id and the rare extras as an index into `RareTable`.
#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct ExtrasRecord {
    /// The object's inline property values, undefined until the object moves its own in.
    pub(crate) inline_properties: [Value; INLINE_PROPERTY_COUNT],
    /// An array's storage position.
    pub(crate) arena_start: u32,
    /// The object's indexed store, as an ElementRun id (`NO_PART` for none).
    pub(crate) elements: u32,
    /// What has been recorded about the object's properties (`ElementFacts`).
    pub(crate) element_facts: u8,
    /// The index of the record's `RareExtras` in `RareTable` (`NO_PART` for none).
    pub(crate) rare: u32,
}

// SAFETY: the fields are `Value` words (which name heap slots by index), integers and ids; none
// holds an address, and every bit pattern is a valid record.
unsafe impl Relocatable for ExtrasRecord {}

impl ExtrasRecord {
    /// A record with undefined inline values (as `DisplacedInline`) and no elements or rare extras.
    pub(crate) const EMPTY: Self = Self {
        inline_properties: [Value::UNDEFINED; INLINE_PROPERTY_COUNT],
        arena_start: 0,
        elements: NO_PART,
        element_facts: 0,
        rare: NO_PART,
    };
}

/// Byte offsets of the record's fields, which the staged layout derives from (`OBJECT.extras_*`).
pub(crate) const RECORD_INLINE_PROPERTIES_OFFSET: usize =
    std::mem::offset_of!(ExtrasRecord, inline_properties);
pub(crate) const RECORD_ARENA_START_OFFSET: usize = std::mem::offset_of!(ExtrasRecord, arena_start);
pub(crate) const RECORD_ELEMENTS_OFFSET: usize = std::mem::offset_of!(ExtrasRecord, elements);
pub(crate) const RECORD_ELEMENT_FACTS_OFFSET: usize =
    std::mem::offset_of!(ExtrasRecord, element_facts);
pub(crate) const RECORD_RARE_OFFSET: usize = std::mem::offset_of!(ExtrasRecord, rare);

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

/// Object extras records (`records`, the arena a snapshot maps) and their rare extras (`rare`).
pub(crate) struct ExtrasArena {
    pub(super) records: SideArena<ExtrasRecord>,
    rare: RareTable,
}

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
        Some(Self { records: SideArena::new()?, rare: RareTable::new() })
    }

    /// A new record, `ExtrasRecord::EMPTY`. `None` past the arena's range.
    pub(crate) fn alloc(&mut self) -> Option<ArenaId<ExtrasRecord>> {
        let id = self.records.alloc(1)?;
        self.records.run_mut(id, 1)[0] = ExtrasRecord::EMPTY;
        Some(id)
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

    /// Frees the record and its rare extras, for reuse by `alloc`.
    pub(crate) fn release(&mut self, id: ArenaId<ExtrasRecord>) {
        let index = self.record(id).rare;
        self.rare.release(index);
        self.records.release(id, 1);
    }
}
