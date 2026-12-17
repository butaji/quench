//! Proofs that answer a `[[Get]]` without walking its receiver's chain. A symbol-keyed read
//! (`this[kState]`), and the VM's own reads of named properties (a promise's `constructor`
//! and `then`, an iterator result's `done`), have no compiler cache site, so each read would
//! look the key up in every shape from the receiver to its holder. A proof records where the
//! walk from a receiver of one layout found `key`: an own data slot, a data slot or accessor
//! of a prototype, or nowhere. Every prototype the walk passed was marked a prototype, and
//! the proof's entry is held under their subjects (`heap::Dependencies::prove_fact`): a
//! change to one, or its death, clears the entry, and shape compaction clears the table, so
//! a proof never names a changed chain or a reused record or shape, and a use compares no
//! epoch. A key the shape holds keeps its symbol alive.

use super::property_key::PropertyKey;
use super::shape_memo::{ZeroedEntries, shape_key_index};
use super::{Value, Vm};
use std::cell::{Cell, OnceCell};
use quench_edge::{LayoutId, ShapeId};

/// Direct-mapped entries: a power of two. Node's streams and Fastify's request and reply
/// objects read a few dozen symbol keys per request, and host natives read named keys on
/// many shapes through the same table: at 512 entries, collisions alone missed 12-21% of
/// undici's and Fastify's reads, at 4096 entries 4-10%.
const SYMBOL_LOAD_PROOF_ENTRIES: usize = 1 << 12;

/// Where a proved walk found the key, from a receiver of one layout (`Object::layout_id`:
/// its shape and its prototype link together). The holder of an inherited answer is not
/// kept: it is the object `hops` prototype links up from the receiver, which the entry's
/// subjects keep fixed (`Vm::proof_holder`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum SymbolLoadAnswer {
    /// An own data property in this slot of the receiver's shape.
    Own(u32),
    /// A data property in this slot of the holder `hops` links up.
    Inherited { hops: u8, slot: u32 },
    /// No object on the receiver's chain has the key.
    Absent,
    /// An accessor in this slot of the holder `hops` links up: the read calls its getter,
    /// which only the general path does.
    Getter { hops: u8, slot: u32 },
}

/// K-ENTRY (research/nojit/system/contracts/K-ENTRY.txt): one 16-byte entry, the tag word
/// `layout | key32 << 32` and the answer word `slot:24 | hops:4 | kind:4`. Zero bits are an
/// empty entry (kind 0). An inherited, absent or getter answer holds while every prototype
/// its walk passed keeps its layout: the walk's subjects list the entry, and a change to any
/// of them clears its tag (`heap::FactStore`).
#[derive(Clone, Copy)]
#[repr(C, align(16))]
struct FactEntry {
    tag: u64,
    answer: u64,
}

impl super::lazy_table::EmptyEntry for FactEntry {
    const EMPTY: Self = Self { tag: 0, answer: 0 };
}

pub(super) const KIND_OWN: u64 = 1;
pub(super) const KIND_INHERITED: u64 = 2;
pub(super) const KIND_ABSENT: u64 = 3;
/// The receiver's own shape lacks the key; nothing said of its chain, so no read answers by it.
pub(super) const KIND_ABSENT_OWN: u64 = 4;
/// An accessor `hops` links up (0: the receiver's own), whose getter and setter the holder's
/// slot attributes give.
pub(super) const KIND_GETTER: u64 = 5;
/// `KIND_GETTER` whose slot holds the getter itself (an accessor without a setter).
pub(super) const KIND_GETTER_SLOT: u64 = 6;
/// `KIND_GETTER` whose slot holds an accessor pair cell.
pub(super) const KIND_GETTER_PAIR: u64 = 7;

/// The parts of an answer word (`FactEntry`): its kind, slot and hops.
#[derive(Clone, Copy)]
pub(super) struct FactWord(u64);

impl FactWord {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn kind(self) -> u64 {
        (self.0 >> ANSWER_KIND_SHIFT) & ANSWER_FIELD_MASK
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn slot(self) -> usize {
        (self.0 & u64::from(SLOT_LIMIT - 1)) as usize
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn hops(self) -> u8 {
        ((self.0 >> ANSWER_HOPS_SHIFT) & ANSWER_FIELD_MASK) as u8
    }
}
/// Slots and hops an entry can name; a walk past either is not recorded.
const SLOT_LIMIT: u32 = 1 << 24;
const HOPS_LIMIT: u8 = 1 << 4;
/// Where an answer word keeps its kind (above its hops) and its hops (above its slot).
const ANSWER_KIND_SHIFT: u32 = 28;
const ANSWER_HOPS_SHIFT: u32 = 24;
/// A kind or hops field of an answer word: four bits.
const ANSWER_FIELD_MASK: u64 = 0xf;
/// A tag keeps the key above its layout.
const TAG_KEY_SHIFT: u32 = 32;

impl FactEntry {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn tag(layout: LayoutId, key32: u32) -> u64 {
        u64::from(layout.raw()) | u64::from(key32) << TAG_KEY_SHIFT
    }

    /// The table index of `key32` on a receiver of `layout`: the layout's raw word hashed as a shape key.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn index(layout: LayoutId, key32: u32) -> usize {
        shape_key_index(ShapeId::from_raw(layout.raw()), key32, SYMBOL_LOAD_PROOF_ENTRIES.trailing_zeros())
    }

    fn encode(answer: SymbolLoadAnswer) -> Option<u64> {
        let (kind, hops, slot) = match answer {
            SymbolLoadAnswer::Own(slot) => (KIND_OWN, 0, slot),
            SymbolLoadAnswer::Inherited { hops, slot } => (KIND_INHERITED, hops, slot),
            SymbolLoadAnswer::Absent => (KIND_ABSENT, 0, 0),
            SymbolLoadAnswer::Getter { hops, slot } => (KIND_GETTER, hops, slot),
        };
        (slot < SLOT_LIMIT && hops < HOPS_LIMIT).then(|| {
            u64::from(slot) | u64::from(hops) << ANSWER_HOPS_SHIFT | kind << ANSWER_KIND_SHIFT
        })
    }

    /// The answer this entry's word holds.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn decode(word: u64) -> Option<SymbolLoadAnswer> {
        let slot = (word & u64::from(SLOT_LIMIT - 1)) as u32;
        let hops = ((word >> ANSWER_HOPS_SHIFT) & ANSWER_FIELD_MASK) as u8;
        match (word >> ANSWER_KIND_SHIFT) & ANSWER_FIELD_MASK {
            KIND_OWN => Some(SymbolLoadAnswer::Own(slot)),
            KIND_INHERITED => Some(SymbolLoadAnswer::Inherited { hops, slot }),
            KIND_ABSENT => Some(SymbolLoadAnswer::Absent),
            KIND_GETTER | KIND_GETTER_SLOT | KIND_GETTER_PAIR => {
                Some(SymbolLoadAnswer::Getter { hops, slot })
            }
            _ => None,
        }
    }
}

/// The fact entries, in a zeroed mapping made at the first record, so a program that never
/// records keeps none of its 64 KiB resident. Each entry has a holder word beside it: the record
/// id of an inherited or getter answer's holder (`SymbolLoadProofs::holder`), so a hit names its
/// holder without walking `hops` links. The subjects that keep the answer keep its holder, as
/// they keep its hops.
#[derive(Default)]
struct FactEntries {
    base: OnceCell<FactTable>,
}

type FactTable = ZeroedEntries<Cell<FactEntry>, SYMBOL_LOAD_PROOF_ENTRIES, Cell<u32>>;

impl FactEntries {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn slot(&self, index: usize) -> Option<FactEntry> {
        self.base.get().map(|entries| entries.read(index))
    }

    /// The holder word of entry `index`, beside the entries in the same mapping.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn holder(&self, index: usize) -> Option<&Cell<u32>> {
        self.base.get().map(|entries| entries.word_of(index))
    }

    /// The entries, mapped at the first record.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn table(&self) -> &FactTable {
        match self.base.get() {
            Some(entries) => entries,
            None => self.allocate(),
        }
    }

    #[cold]
    #[inline(never)]
    fn allocate(&self) -> &FactTable {
        // SAFETY: both the proof and its holder contain only unsigned words.
        self.base.get_or_init(|| unsafe { ZeroedEntries::new() })
    }
}

#[derive(Default)]
pub(super) struct SymbolLoadProofs {
    entries: FactEntries,
    /// Per read site: the own data slot a proof gave the site's last receiver layout and key
    /// (`SiteOwnRead`), so the site's next read of that pair is one compare.
    sites: super::shape_memo::DirectMappedTable<SiteOwnRead, SITE_OWN_READ_ENTRIES>,
}

/// Direct-mapped site entries: a power of two. A request's symbol-keyed reads run at a few
/// hundred lane records (Node's Readable state reads), most of them monomorphic.
pub(super) const SITE_OWN_READ_ENTRIES: usize = 1 << 9;

/// A site's last own-slot answer: what `SymbolLoadAnswer::Own` said for `key` on a receiver
/// of `layout`, recorded at the read site `site` (a lane record's address). The site only
/// spreads the entries; the answer is a fact of the layout and key alone, which no epoch
/// retires.
#[derive(Clone, Copy, PartialEq, Eq)]
struct SiteOwnRead {
    site: usize,
    layout: LayoutId,
    key: Value,
    slot: u32,
}

impl SymbolLoadProofs {
    /// The answer a proof for `key` on a receiver of `layout` holds.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn answer(&self, layout: LayoutId, key: PropertyKey) -> Option<SymbolLoadAnswer> {
        let key32 = key.key32()?;
        let index = FactEntry::index(layout, key32);
        let entry = self.entries.slot(index)?;
        if entry.tag != FactEntry::tag(layout, key32) {
            return None;
        }
        FactEntry::decode(entry.answer)
    }

    /// The answer word of the entry for `key32` on a receiver of `layout`: the one probe a
    /// generic load makes, an own slot answered from it at once.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn word(&self, layout: LayoutId, key32: u32) -> Option<FactWord> {
        let index = FactEntry::index(layout, key32);
        let entry = self.entries.slot(index)?;
        (entry.tag == FactEntry::tag(layout, key32)).then_some(FactWord(entry.answer))
    }

    /// The record id of the holder the entry for `key32` on `layout` names, where its answer
    /// (checked by the caller) is an inherited one or a getter.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn holder(&self, layout: LayoutId, key32: u32) -> Option<u32> {
        self.entries
            .holder(FactEntry::index(layout, key32))
            .map(std::cell::Cell::get)
    }

    /// Records `answer` for `key` on receivers of `layout`, with its holder's record id plus
    /// one (0 for none), and the entry it took: a caller whose answer read prototypes holds
    /// the entry under their subjects (`heap::Dependencies::prove_fact`).
    pub(super) fn record_with_holder(
        &self,
        layout: LayoutId,
        key: PropertyKey,
        answer: SymbolLoadAnswer,
        holder: u32,
    ) -> Option<u32> {
        let (key32, word) = (key.key32()?, FactEntry::encode(answer)?);
        Some(self.store(layout, key32, word, holder))
    }

    /// Records an accessor `hops` links up at `slot`, of the accessor kind `kind`
    /// (`KIND_GETTER`, `KIND_GETTER_SLOT` or `KIND_GETTER_PAIR`), with its holder's record id
    /// plus one (0 for none), and the entry it took.
    pub(super) fn record_accessor(
        &self,
        layout: LayoutId,
        key32: u32,
        hops: u8,
        slot: u32,
        kind: u64,
        holder: u32,
    ) -> Option<u32> {
        (slot < SLOT_LIMIT && hops < HOPS_LIMIT).then(|| {
            self.store(
                layout,
                key32,
                u64::from(slot) | u64::from(hops) << ANSWER_HOPS_SHIFT | kind << ANSWER_KIND_SHIFT,
                holder,
            )
        })
    }

    fn store(&self, layout: LayoutId, key32: u32, word: u64, holder: u32) -> u32 {
        let entries = self.entries.table();
        let index = FactEntry::index(layout, key32);
        entries.write(
            index,
            FactEntry {
                tag: FactEntry::tag(layout, key32),
                answer: word,
            },
        );
        entries.word_of(index).set(holder);
        index as u32
    }

    /// The entries as the heap's dependency table clears them, once a record mapped them.
    pub(super) fn store_handle(&self) -> Option<crate::heap::FactStore> {
        const { assert!(size_of::<FactEntry>() == size_of::<[Cell<u64>; 2]>()) };
        self.entries.base.get().map(|entries| {
            crate::heap::FactStore::new(entries.base().cast(), SYMBOL_LOAD_PROOF_ENTRIES as u32)
        })
    }

    /// Records that a receiver of `layout` lacks `key32` among its own names, where no entry
    /// for the pair says more (any other answer implies it).
    pub(super) fn record_absent_own(&self, layout: LayoutId, key32: u32) {
        let index = FactEntry::index(layout, key32);
        let tag = FactEntry::tag(layout, key32);
        let table = self.entries.table();
        if table.read(index).tag != tag {
            table.write(
                index,
                FactEntry {
                    tag,
                    answer: KIND_ABSENT_OWN << ANSWER_KIND_SHIFT,
                },
            );
        }
    }

    /// The own data slot site `site` last read `key` from on a receiver of `layout`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn site_own_slot(&self, site: usize, layout: LayoutId, key: Value) -> Option<u32> {
        self.sites
            .get(site_index(site))
            .filter(|read| read.site == site && read.layout == layout && read.key == key)
            .map(|read| read.slot)
    }

    /// Records at `site` the own slot a proof gives `property` on a receiver of `layout`, if it
    /// gives one, for reads whose key value is `key`.
    pub(super) fn record_site_own_slot(
        &self,
        site: usize,
        layout: LayoutId,
        key: Value,
        property: PropertyKey,
    ) {
        if let Some(SymbolLoadAnswer::Own(slot)) = self.answer(layout, property) {
            self.sites.set(
                site_index(site),
                SiteOwnRead {
                    site,
                    layout,
                    key,
                    slot,
                },
            );
        }
    }

    fn clear_entries(&self) {
        if let Some(entries) = self.entries.base.get() {
            entries.clear();
        }
    }

    pub(super) fn clear(&self) {
        self.clear_entries();
        self.sites.clear();
    }
}

/// Lane records are at least this many bytes apart (a handler pointer and an operand word),
/// so a site's address shifted by it spreads neighbouring sites over the entries.
const SITE_ADDRESS_SHIFT: u32 = std::mem::size_of::<usize>().trailing_zeros() + 1;

/// The entry of a `SITE_OWN_READ_ENTRIES`-entry site table that lane site `site` (a record's
/// address) maps to: its address past the alignment of a record.
pub(super) fn site_index(site: usize) -> usize {
    (site >> SITE_ADDRESS_SHIFT) & (SITE_OWN_READ_ENTRIES - 1)
}

impl Vm {
    /// The getter a symbol-keyed read of `key` on `object` calls, where a proof records it
    /// (`SymbolLoadAnswer::Getter`).
    pub fn proved_symbol_getter(&self, object: Value, key: Value) -> Option<Value> {
        self.proved_getter(object, PropertyKey::symbol(key))
    }

    /// The getter a read of `key` on `object` calls, where a proof records it: the accessor
    /// fact decoder (`Vm::fact_accessor`) answers it for the receiver's layout.
    pub(super) fn proved_getter(&self, object: Value, key: PropertyKey) -> Option<Value> {
        let data = self.heap.ordinary_object(object)?;
        self.fact_accessor(data, key, false).flatten()
    }

    /// The holder of an inherited proof answer: the object `hops` prototype links up from the
    /// receiver record `data`. The subjects the answer's entry is held under fix every link,
    /// which may be any object whose shape answers the key (`Vm::prove_load`), an array's
    /// among them.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn proof_holder<'a>(
        &'a self,
        data: &'a crate::heap::Object,
        hops: u8,
    ) -> Option<&'a crate::heap::Object> {
        let mut link = data;
        for _ in 0..hops {
            link = self.heap.object(link.proto())?;
        }
        Some(link)
    }
}

#[cfg(test)]
#[test]
fn sparse_fact_retirement_preserves_the_mapping_and_rearms_every_source() {
    let proofs = SymbolLoadProofs::default();
    let layout = LayoutId::from_raw(19);
    let key = PropertyKey::string(crate::bytecode::Atom::from_raw(37));
    let key32 = key.key32().unwrap();
    let answer = SymbolLoadAnswer::Inherited { hops: 2, slot: 5 };
    proofs.record_with_holder(layout, key, answer, 42).unwrap();
    let base = proofs.entries.table().base();
    assert_eq!(proofs.answer(layout, key), Some(answer));
    assert_eq!(proofs.holder(layout, key32), Some(42));
    proofs.clear();
    assert!(proofs.word(layout, key32).is_none());
    proofs.record_absent_own(layout, key32);
    assert!(proofs.word(layout, key32).is_some());
    proofs.clear();
    assert!(proofs.word(layout, key32).is_none());
    proofs
        .record_accessor(layout, key32, 1, 7, KIND_GETTER, 99)
        .unwrap();
    assert_eq!(proofs.holder(layout, key32), Some(99));
    proofs.clear();
    assert!(proofs.word(layout, key32).is_none());
    assert_eq!(proofs.entries.table().base(), base);
}
