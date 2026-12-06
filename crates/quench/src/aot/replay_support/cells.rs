//! The cells of a page (`collector`): how many a size class's page holds, and which one holds an address, found by a
//! multiply where a division would cost tens of cycles per pointer the marking reads.

use super::{CLASSES, CLASS_BYTES, PAGE_BYTES, SMALL_MOST};

/// `CLASS_BYTES` as the run reads them, by class: each fits 16 bits (`SMALL_MOST`), so the table is a quarter of
/// its words, and one table serves both halves of `KINDS` (`class_index`).
static CELL_BYTES: [u16; CLASSES] = cell_bytes();

/// `CLASS_BYTES`, narrowed.
const fn cell_bytes() -> [u16; CLASSES] {
    let mut table = [0; CLASSES];
    let mut class = 0;
    while class < CLASSES {
        table[class] = CLASS_BYTES[class] as u16;
        class += 1;
    }
    table
}

/// The size class of a kind of either half of `KINDS`.
pub(super) const fn class_index(kind: usize) -> usize {
    if kind < CLASSES {
        kind
    } else {
        kind - CLASSES
    }
}

/// The cell bytes of class `class`, a class index (either half of `KINDS`).
pub(crate) fn class_bytes(class: usize) -> usize {
    CELL_BYTES
        .get(class_index(class))
        .map_or(SMALL_MOST, |bytes| usize::from(*bytes))
}

/// The bits a reciprocal is scaled by: `offset * CLASS_RECIPROCALS[class] >> RECIPROCAL_SHIFT` is `offset / bytes`.
pub(super) const RECIPROCAL_SHIFT: u32 = 32;
/// Per class, `ceil(2^32 / bytes)`: for every offset in a page and every cell size, both below 2^16, the scaled
/// product is the quotient exactly, so finding the cell under an address takes a multiply, not a division. Each is
/// below 2^29 (the least cell is 16 bytes), a 32-bit word.
pub(super) static CLASS_RECIPROCALS: [u32; CLASSES] = class_reciprocals();
/// Per class, the cells a page holds: at most a page over the least cell, 2^12, a 16-bit word.
pub(super) static CLASS_CELLS: [u16; CLASSES] = class_cells();

/// `CLASS_RECIPROCALS`.
const fn class_reciprocals() -> [u32; CLASSES] {
    let mut table = [0; CLASSES];
    let mut class = 0;
    while class < CLASSES {
        table[class] = (1u64 << RECIPROCAL_SHIFT).div_ceil(CLASS_BYTES[class] as u64) as u32;
        class += 1;
    }
    table
}

/// `CLASS_CELLS`.
const fn class_cells() -> [u16; CLASSES] {
    let mut table = [0; CLASSES];
    let mut class = 0;
    while class < CLASSES {
        table[class] = cells(CLASS_BYTES[class]) as u16;
        class += 1;
    }
    table
}

/// The cells of `size` bytes a page holds.
pub(super) const fn cells(size: usize) -> usize {
    match PAGE_BYTES.checked_div(size) {
        Some(cells) => cells,
        None => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The reciprocal finds the cell of every offset of a page, for every class, as the division does, and each class's
    /// cells fit their narrowed word.
    #[test]
    fn reciprocal_cell_is_the_quotient_for_every_page_offset() {
        for class in 0..CLASSES {
            assert_eq!(
                usize::from(CLASS_CELLS[class]),
                PAGE_BYTES / CLASS_BYTES[class],
                "class {class}"
            );
            for offset in 0..PAGE_BYTES {
                let cell = (offset as u64 * u64::from(CLASS_RECIPROCALS[class]) >> RECIPROCAL_SHIFT)
                    as usize;
                assert_eq!(
                    cell,
                    offset / CLASS_BYTES[class],
                    "class {class} offset {offset}"
                );
            }
        }
    }
}
