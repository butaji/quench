// The field cache entry as generated code reads it. ONE source: the runtime's `FieldCache` (`vm.rs`)
// stores and loads through `FieldCacheWords`, its `EMPTY_CACHE` is `EMPTY`, and
// `layout_offsets::NATIVE_FIELD_CACHE_LAYOUT` takes the offsets (`offset_of!`) and the complements
// from here. Plain words only, so the file compiles in the stencil crate with `core` alone.
#![allow(dead_code)]

/// The receiver word of an empty entry, and of a receiver no shape names (`Vm::NO_FIELD_RECEIVER`).
pub(crate) const NO_RECEIVER: u32 = u32::MAX;
/// The holder word an own data field's entry names, and an empty entry's holder word.
pub(crate) const NO_HOLDER: u32 = u32::MAX;

/// The layout id of no holder: layout 0 is the all-zero header, which no holder record takes
/// (`heap::layouts`), so a zero `holder_id` word names no id.
pub(crate) const NO_HOLDER_LAYOUT: u32 = 0;

/// One entry's four stored words, named and `repr(C)` with no padding. The first three are
/// complemented against `EMPTY`, so the empty entry stores as zero words and a zeroed table reads
/// as empty; `holder_id` is stored as is, its empty value being zero.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FieldCacheWords {
    /// The receiver shape, complemented against `EMPTY.receiver`.
    pub(crate) receiver: u32,
    /// The holder, complemented against `EMPTY.holder`.
    pub(crate) holder: u32,
    /// The slot, complemented against `EMPTY.slot`.
    pub slot: u32,
    /// The holder's layout id where the holder object was at hand when the entry was recorded,
    /// else `NO_HOLDER_LAYOUT`. Its shape (`layouts::auxiliary`) is `holder`, when set.
    pub(crate) holder_id: u32,
}

/// The empty entry: no receiver, no holder, slot zero, no holder layout.
pub(crate) const EMPTY: FieldCacheWords = FieldCacheWords {
    receiver: NO_RECEIVER,
    holder: NO_HOLDER,
    slot: 0,
    holder_id: NO_HOLDER_LAYOUT,
};

impl FieldCacheWords {
    /// The stored words of an entry with the values `receiver`, `holder`, `slot` and `holder_id`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) const fn encode(receiver: u32, holder: u32, slot: u32, holder_id: u32) -> Self {
        Self {
            receiver: receiver ^ EMPTY.receiver,
            holder: holder ^ EMPTY.holder,
            slot: slot ^ EMPTY.slot,
            holder_id: holder_id ^ EMPTY.holder_id,
        }
    }

    /// The values a stored entry holds (`receiver`, `holder`, `slot`, `holder_id`), the inverse of `encode`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) const fn decode(self) -> (u32, u32, u32, u32) {
        (
            self.receiver ^ EMPTY.receiver,
            self.holder ^ EMPTY.holder,
            self.slot ^ EMPTY.slot,
            self.holder_id ^ EMPTY.holder_id,
        )
    }
}

/// Bits in one byte of a stored word.
pub(crate) const BYTE_BITS: u32 = u8::BITS;

/// The byte of a stored slot word that counts how many places of a lane body's leaves named the
/// site (`Vm::note_field_leave`), written on that path only and kept across refills. The slot is
/// in the low half and a store class in byte 2 (`general_store`).
pub(crate) const SLOT_LEAVES_BYTE: u32 = 3;

/// The shift that brings a slot word's leaves byte to the low bits.
pub(crate) const LEAVES_SHIFT: u32 = SLOT_LEAVES_BYTE * BYTE_BITS;

/// The leaves byte's mask, which is also its saturated count.
pub(crate) const LEAVES_MASK: u32 = u8::MAX as u32;

/// The mask of a stored slot word's slot: its low half. The bytes above it hold the leaves count and store class.
pub(crate) const SLOT_MASK: u32 = u16::MAX as u32;

/// The key of a receiver and holder pair: the receiver in the high word, the holder in the low.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn pair_key(receiver: u32, holder: u32) -> u64 {
    (u64::from(receiver) << u32::BITS) | u64::from(holder)
}
