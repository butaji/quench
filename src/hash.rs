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
#[inline(always)]
pub fn mix(h: u64, x: u64) -> u64 {
    (h ^ x).wrapping_mul(GOLDEN).rotate_left(HALF_BITS - 1)
}

#[inline]
pub fn hash_bytes64(b: &[u8]) -> u64 {
    let mut h = (b.len() as u64).wrapping_mul(GOLDEN);
    let (chunks, rest) = b.as_chunks::<WORD>();
    for &c in chunks {
        h = (h ^ u64::from_le_bytes(c)).wrapping_mul(GOLDEN).rotate_left(HALF_BITS - 1);
    }
    // Break the chunk/tail cancellation in short ids before adding the tail.
    h ^= h >> 30;
    h = h.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h ^= h >> 27;
    let mut tail = [0u8; WORD];
    tail[..rest.len()].copy_from_slice(rest);
    h = (h ^ u64::from_le_bytes(tail)).wrapping_mul(GOLDEN);
    h ^= h >> 30;
    h = h.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h ^= h >> 27;
    h = h.wrapping_mul(0x94d0_49bb_1331_11eb);
    h ^ (h >> 31)
}

#[inline]
pub fn hash_bytes(b: &[u8]) -> u32 {
    let mut h = (b.len() as u64).wrapping_mul(GOLDEN);
    let (chunks, rest) = b.as_chunks::<WORD>();
    for &c in chunks {
        h = (h ^ u64::from_le_bytes(c)).wrapping_mul(GOLDEN).rotate_left(HALF_BITS - 1);
    }
    let mut tail = [0u8; WORD];
    tail[..rest.len()].copy_from_slice(rest);
    h = (h ^ u64::from_le_bytes(tail)).wrapping_mul(GOLDEN);
    (h ^ (h >> HALF_BITS)) as u32
}

/// Hashes words by one multiplication each (Fibonacci hashing), for maps keyed by the program's
/// own words (constants, symbols, values, function addresses), where no flooding defense is needed.
/// `finish` rotates the product's high bits down: hashbrown picks a bucket by the low bits, and a
/// multiply leaves an aligned key's low bits zero.
#[derive(Default)]
pub struct WordHasher(u64);

/// Where `WordHasher::finish` rotates the product to (rustc-hash's choice).
const FINISH_ROTATE: u32 = 26;

impl std::hash::Hasher for WordHasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.0.rotate_left(FINISH_ROTATE)
    }
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let (chunks, rest) = bytes.as_chunks::<WORD>();
        for &c in chunks {
            self.write_u64(u64::from_le_bytes(c));
        }
        if !rest.is_empty() {
            let mut tail = [0u8; WORD];
            tail[..rest.len()].copy_from_slice(rest);
            self.write_u64(u64::from_le_bytes(tail));
        }
    }
    #[inline]
    fn write_u8(&mut self, w: u8) {
        self.write_u64(u64::from(w));
    }
    #[inline]
    fn write_u32(&mut self, w: u32) {
        self.write_u64(u64::from(w));
    }
    #[inline]
    fn write_u64(&mut self, w: u64) {
        self.0 = (self.0 ^ w).wrapping_mul(GOLDEN);
    }
    #[inline]
    fn write_usize(&mut self, w: usize) {
        self.write_u64(w as u64);
    }
}

/// The one map and set of the crate: keys the program owns, hashed by `WordHasher` (no per-process
/// random seed, so no `getrandom` at startup, and no SipHash per lookup).
pub type FastMap<K, V> = std::collections::HashMap<K, V, std::hash::BuildHasherDefault<WordHasher>>;
pub type FastSet<K> = std::collections::HashSet<K, std::hash::BuildHasherDefault<WordHasher>>;
