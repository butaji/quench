//! The cells of a page (`collector`): how many a size class's page holds, and which one holds an address, found by a
//! multiply where a division would cost tens of cycles per pointer the marking reads.

use super::{KIND_BYTES, KINDS, PAGE_BYTES};

/// The bits a reciprocal is scaled by: `offset * KIND_RECIPROCALS[kind] >> RECIPROCAL_SHIFT` is `offset / bytes`.
pub(super) const RECIPROCAL_SHIFT: u32 = 32;
/// Per kind, `ceil(2^32 / bytes)`: for every offset in a page and every cell size, both below 2^16, the scaled
/// product is the quotient exactly, so finding the cell under an address takes a multiply, not a division.
pub(super) static KIND_RECIPROCALS: [u64; KINDS] = kind_reciprocals();
/// Per kind, the cells a page holds.
pub(super) static KIND_CELLS: [usize; KINDS] = kind_cells();

/// `KIND_RECIPROCALS`.
const fn kind_reciprocals() -> [u64; KINDS] {
    let mut table = [0; KINDS];
    let mut kind = 0;
    while kind < KINDS {
        table[kind] = (1u64 << RECIPROCAL_SHIFT).div_ceil(KIND_BYTES[kind] as u64);
        kind += 1;
    }
    table
}

/// `KIND_CELLS`.
const fn kind_cells() -> [usize; KINDS] {
    let mut table = [0; KINDS];
    let mut kind = 0;
    while kind < KINDS {
        table[kind] = cells(KIND_BYTES[kind]);
        kind += 1;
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

    /// The reciprocal finds the cell of every offset of a page, for every kind, as the division does.
    #[test]
    fn reciprocal_cell_is_the_quotient_for_every_page_offset() {
        for kind in 0..KINDS {
            for offset in 0..PAGE_BYTES {
                let cell = (offset as u64 * KIND_RECIPROCALS[kind] >> RECIPROCAL_SHIFT) as usize;
                assert_eq!(cell, offset / KIND_BYTES[kind], "kind {kind} offset {offset}");
            }
        }
    }
}
