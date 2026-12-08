//! The cells of a page (`collector`): how many a size class's page holds, and which one holds an address, found by a
//! multiply where a division would cost tens of cycles per pointer the marking reads; and which size class holds an
//! object of a given size.

use super::{CLASSES, CLASS_BYTES, KINDS, PAGE_BYTES, SMALL_MOST};

/// What finding a cell under an address reads of its page's kind, in one word so one load serves the lookup: the
/// cell's bytes, the cells a page holds (at most a page over the least cell, 2^12) and `ceil(2^32 / bytes)`. For every
/// offset in a page and every cell size, both below 2^16, `offset * reciprocal >> RECIPROCAL_SHIFT` is the quotient
/// exactly, so the cell takes a multiply, not a division; each reciprocal is below 2^29 (the least cell is 16 bytes).
#[derive(Clone, Copy)]
pub(super) struct Cut {
    pub(super) reciprocal: u32,
    pub(super) bytes: u16,
    pub(super) cells: u16,
}

/// The bits a reciprocal is scaled by (`Cut`).
pub(super) const RECIPROCAL_SHIFT: u32 = 32;
/// Each kind's `Cut`: both halves of `KINDS` share their class's `CLASS_BYTES`.
pub(super) static CUTS: [Cut; KINDS] = cuts();

/// `CUTS`.
const fn cuts() -> [Cut; KINDS] {
    let mut table = [Cut {
        reciprocal: 0,
        bytes: 0,
        cells: 0,
    }; KINDS];
    let mut kind = 0;
    while kind < KINDS {
        let bytes = CLASS_BYTES[kind % CLASSES];
        table[kind] = Cut {
            reciprocal: (1u64 << RECIPROCAL_SHIFT).div_ceil(bytes as u64) as u32,
            bytes: bytes as u16,
            cells: cells(bytes) as u16,
        };
        kind += 1;
    }
    table
}

/// The cell bytes of kind `kind` (either half of `KINDS`).
pub(crate) fn class_bytes(kind: usize) -> usize {
    CUTS.get(kind)
        .map_or(SMALL_MOST, |cut| usize::from(cut.bytes))
}

/// The cells of `size` bytes a page holds.
pub(super) const fn cells(size: usize) -> usize {
    match PAGE_BYTES.checked_div(size) {
        Some(cells) => cells,
        None => 0,
    }
}

/// The tiers of object sizes the class lookup reads, each the bytes it reaches and its granule's shift: every class
/// boundary in a tier falls on a granule's edge (asserted where `CLASS_TABLE` is built), so one entry per granule
/// names the class of every size in it; a tier's granules below the last one's reach are never read. The classes step by a word to 128 bytes, by 32 to a KB and by 256 past it.
const TIERS: [(usize, u32); 3] = [(128, 3), (1024, 5), (SMALL_MOST, 8)];
/// Each tier's first entry in `CLASS_TABLE`, and the table's length past the last.
const TIER_STARTS: [usize; TIERS.len() + 1] = tier_starts();
/// The class of each granule of each tier: the least class whose cells hold the granule's bytes.
static CLASS_TABLE: [u8; TIER_STARTS[TIERS.len()]] = class_table();

/// `TIER_STARTS`: a tier holds its granules from zero through its reach.
const fn tier_starts() -> [usize; TIERS.len() + 1] {
    let mut starts = [0; TIERS.len() + 1];
    let mut tier = 0;
    while tier < TIERS.len() {
        let (reach, shift) = TIERS[tier];
        starts[tier + 1] = starts[tier] + (reach >> shift) + 1;
        tier += 1;
    }
    starts
}

/// `CLASS_TABLE`.
const fn class_table() -> [u8; TIER_STARTS[TIERS.len()]] {
    let mut table = [0u8; TIER_STARTS[TIERS.len()]];
    let mut tier = 0;
    while tier < TIERS.len() {
        let (reach, shift) = TIERS[tier];
        let (mut granule, mut class) = (0, 0);
        while granule <= reach >> shift {
            while CLASS_BYTES[class] < granule << shift {
                class += 1;
            }
            let below = if granule == 0 { 0 } else { (granule - 1) << shift };
            let read = tier == 0 || below >= TIERS[tier - 1].0;
            assert!(!read || class == 0 || CLASS_BYTES[class - 1] <= below, "a class boundary inside a granule");
            table[TIER_STARTS[tier] + granule] = class as u8;
            granule += 1;
        }
        tier += 1;
    }
    table
}

/// The class (an index of `CLASS_BYTES`) of an object of `bytes`, where a class holds it; read without a bounds
/// panic, which the image's support does not link.
#[inline(always)]
pub(super) fn class_of(bytes: usize) -> Option<usize> {
    let (start, &(_, shift)) = TIER_STARTS.iter().zip(&TIERS).find(|&(_, &(reach, _))| bytes <= reach)?;
    CLASS_TABLE.get(start + bytes.div_ceil(1 << shift)).map(|&class| usize::from(class))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every size a class holds takes the least class whose cells hold it; past them, none.
    #[test]
    fn every_small_size_takes_its_least_class() {
        for bytes in 0..=SMALL_MOST {
            let least = CLASS_BYTES.iter().position(|&cell| cell >= bytes);
            assert_eq!(class_of(bytes), least, "bytes {bytes}");
        }
        assert_eq!(class_of(SMALL_MOST + 1), None);
    }

    /// The reciprocal finds the cell of every offset of a page, for every class, as the division does, and each class's
    /// cells fit their narrowed word.
    /// The reciprocal finds the cell of every offset of a page, for every kind, as the division does, and each kind's
    /// cells fit their narrowed word.
    #[test]
    fn reciprocal_cell_is_the_quotient_for_every_page_offset() {
        for (kind, cut) in CUTS.iter().enumerate() {
            let bytes = usize::from(cut.bytes);
            assert_eq!(bytes, CLASS_BYTES[kind % CLASSES], "kind {kind}");
            assert_eq!(usize::from(cut.cells), PAGE_BYTES / bytes, "kind {kind}");
            for offset in 0..PAGE_BYTES {
                let cell = (offset as u64 * u64::from(cut.reciprocal) >> RECIPROCAL_SHIFT) as usize;
                assert_eq!(cell, offset / bytes, "kind {kind} offset {offset}");
            }
        }
    }
}
