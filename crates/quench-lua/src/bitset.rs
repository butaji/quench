//! A fixed-length set of bits, one per slot, packed into `u64` words.

#[derive(Default)]
pub struct BitSet {
    words: Vec<u64>,
}

/// The word holding `bit`, and the bit's mask within it.
fn locate(bit: usize) -> (usize, u64) {
    let bits = u64::BITS as usize;
    (bit / bits, 1 << (bit % bits))
}

impl BitSet {
    /// `len` bits, all clear.
    pub fn new(len: usize) -> Self {
        BitSet { words: vec![0; len.div_ceil(u64::BITS as usize)] }
    }

    pub fn get(&self, bit: usize) -> bool {
        let (word, mask) = locate(bit);
        self.words[word] & mask != 0
    }

    pub fn set(&mut self, bit: usize) {
        let (word, mask) = locate(bit);
        self.words[word] |= mask;
    }

    pub fn clear(&mut self, bit: usize) {
        let (word, mask) = locate(bit);
        self.words[word] &= !mask;
    }
}
