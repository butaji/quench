//! A stable 128-bit content digest. The algorithm is fixed (not `std`'s `DefaultHasher`, whose
//! output may change between builds), because digests name files and entries across runs.

/// A content digest: equal digests name equal content for every purpose of the memo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Digest(pub u128);

const SEED_LOW: u64 = 0x243f_6a88_85a3_08d3;
const SEED_HIGH: u64 = 0x1319_8a2e_0370_7344;
const MUL_LOW: u64 = 0x9e37_79b9_7f4a_7c15;
const MUL_HIGH: u64 = 0xc2b2_ae3d_27d4_eb4f;

#[inline]
fn mix(state: u64, word: u64, mul: u64) -> u64 {
    let product = u128::from(state ^ word).wrapping_mul(u128::from(mul));
    (product as u64) ^ ((product >> 64) as u64)
}

impl Digest {
    /// The digest of `bytes`: two independent 64-bit multiply-fold lanes over 8-byte words, with
    /// the length folded in last so prefixes differ.
    pub fn of(bytes: &[u8]) -> Self {
        let (mut low, mut high) = (SEED_LOW, SEED_HIGH);
        let mut words = bytes.chunks_exact(8);
        for word in &mut words {
            let word = u64::from_le_bytes(word.try_into().expect("an 8-byte chunk"));
            low = mix(low, word, MUL_LOW);
            high = mix(high, word.rotate_left(29), MUL_HIGH);
        }
        let mut tail = [0u8; 8];
        tail[..words.remainder().len()].copy_from_slice(words.remainder());
        let tail = u64::from_le_bytes(tail);
        low = mix(low, tail ^ bytes.len() as u64, MUL_LOW);
        high = mix(high, tail.rotate_left(29) ^ (bytes.len() as u64), MUL_HIGH);
        Self(u128::from(low) | (u128::from(mix(high, low, MUL_HIGH)) << 64))
    }

    /// The digest of an ordered sequence of digests (a Merkle node): composition of keys is
    /// itself a key, so a composed block's key is derived from its parts.
    pub fn combine(parts: &[Digest]) -> Self {
        let mut bytes = Vec::with_capacity(parts.len() * 16);
        for part in parts {
            bytes.extend_from_slice(&part.0.to_le_bytes());
        }
        Self::of(&bytes)
    }

    pub const fn to_le_bytes(self) -> [u8; 16] {
        self.0.to_le_bytes()
    }

    pub const fn from_le_bytes(bytes: [u8; 16]) -> Self {
        Self(u128::from_le_bytes(bytes))
    }
}
