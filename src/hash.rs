//! The byte-string hash: one function for the heap's interner and the Block store's symbols.

/// Multiplier of the word hash (the 64-bit golden ratio).
pub const GOLDEN: u64 = 0x9E37_79B9_7F4A_7C15;
const WORD: usize = 8;
pub const HALF_BITS: u32 = 32;

/// An open-addressed table grows when holding `count` entries would fill more than
/// LOAD_NUM / LOAD_DEN of its `cap` slots.
const LOAD_NUM: usize = 3;
const LOAD_DEN: usize = 4;

pub fn overloaded(count: usize, cap: usize) -> bool {
    count * LOAD_DEN > cap * LOAD_NUM
}

/// Word `x` mixed into hash `h`: a structure hashed item by item.
pub fn mix(h: u64, x: u64) -> u64 {
    (h ^ x).wrapping_mul(GOLDEN).rotate_left(HALF_BITS - 1)
}

pub fn hash_bytes(b: &[u8]) -> u32 {
    let mut h = (b.len() as u64).wrapping_mul(GOLDEN);
    let mut chunks = b.chunks_exact(WORD);
    for c in &mut chunks {
        h = (h ^ u64::from_le_bytes(c.try_into().unwrap())).wrapping_mul(GOLDEN).rotate_left(HALF_BITS - 1);
    }
    let mut tail = [0u8; WORD];
    tail[..chunks.remainder().len()].copy_from_slice(chunks.remainder());
    h = (h ^ u64::from_le_bytes(tail)).wrapping_mul(GOLDEN);
    (h ^ (h >> HALF_BITS)) as u32
}
