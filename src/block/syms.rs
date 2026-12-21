//! Interned byte strings of the Block store: a symbol is its index. The bytes of every symbol sit
//! in one buffer, `ends` delimits them, and an open-addressing table of indices finds a symbol by
//! its bytes. Building never allocates per symbol: the buffers grow geometrically.

use crate::hash::hash_bytes;

/// An empty slot of the lookup table.
const EMPTY: u32 = u32::MAX;
/// Starting capacity of the lookup table (a power of two).
const SLOTS_MIN: usize = 256;

#[derive(Clone)]
pub struct Syms {
    bytes: Vec<u8>,
    /// `ends[s]`: the end of symbol `s` in `bytes`; it starts where symbol `s - 1` ends.
    ends: Vec<u32>,
    hashes: Vec<u32>,
    slots: Vec<u32>,
    /// Which symbols are UTF-8 text, decided once as each is interned: bit `s % WORD` of word
    /// `s / WORD`.
    text: Vec<u64>,
}

/// Symbols per word of `Syms::text`.
const WORD: usize = u64::BITS as usize;

impl Default for Syms {
    fn default() -> Self {
        Syms { bytes: Vec::new(), ends: Vec::new(), hashes: Vec::new(), slots: vec![EMPTY; SLOTS_MIN], text: Vec::new() }
    }
}

impl Syms {
    /// No symbols and no buffers: what a store lent out leaves behind (`Blocks::lent`).
    pub const fn lent() -> Syms {
        Syms { bytes: Vec::new(), ends: Vec::new(), hashes: Vec::new(), slots: Vec::new(), text: Vec::new() }
    }

    pub fn len(&self) -> usize {
        self.ends.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ends.is_empty()
    }

    /// The bytes of symbol `s`.
    #[inline]
    pub fn bytes(&self, s: u32) -> &[u8] {
        let s = s as usize;
        let start = if s == 0 { 0 } else { self.ends[s - 1] as usize };
        &self.bytes[start..self.ends[s] as usize]
    }

    /// The hash of symbol `s`'s bytes (`hash_bytes`, kept as it was interned).
    #[inline]
    pub fn hash(&self, s: u32) -> u32 {
        self.hashes[s as usize]
    }

    /// Symbol `s` as text, when it is UTF-8.
    #[inline]
    pub fn str(&self, s: u32) -> Option<&str> {
        let s = s as usize;
        let bytes = self.bytes(s as u32);
        // SAFETY: the bit is set only for bytes `from_utf8` accepted when `s` was interned.
        (self.text[s / WORD] >> (s % WORD) & 1 == 1).then(|| unsafe { std::str::from_utf8_unchecked(bytes) })
    }

    /// The symbol of `b`, interned now if it is new.
    pub fn intern(&mut self, b: &[u8]) -> u32 {
        let h = hash_bytes(b);
        let mask = self.slots.len() - 1;
        let mut i = h as usize & mask;
        loop {
            let s = self.slots[i];
            if s == EMPTY {
                break;
            }
            if self.hashes[s as usize] == h && self.bytes(s) == b {
                return s;
            }
            i = (i + 1) & mask;
        }
        let s = self.ends.len() as u32;
        self.bytes.extend_from_slice(b);
        self.ends.push(self.bytes.len() as u32);
        self.hashes.push(h);
        if (s as usize).is_multiple_of(WORD) {
            self.text.push(0);
        }
        self.text[s as usize / WORD] |= u64::from(std::str::from_utf8(b).is_ok()) << (s as usize % WORD);
        self.slots[i] = s;
        if crate::hash::overloaded(self.ends.len(), self.slots.len()) {
            self.grow();
        }
        s
    }

    /// Drops every symbol at or after `len`, rebuilding the lookup table.
    pub fn truncate(&mut self, len: usize) {
        if len >= self.ends.len() {
            return;
        }
        self.bytes.truncate(if len == 0 { 0 } else { self.ends[len - 1] as usize });
        self.ends.truncate(len);
        self.hashes.truncate(len);
        let words = len.div_ceil(WORD);
        self.text.truncate(words);
        let rem = len % WORD;
        if rem != 0 && let Some(last) = self.text.last_mut() {
            *last &= (1u64 << rem) - 1;
        }
        let cap = len.saturating_mul(4).next_power_of_two().max(SLOTS_MIN);
        self.slots = vec![EMPTY; cap];
        let mask = cap - 1;
        for (s, &h) in self.hashes.iter().enumerate() {
            let mut i = h as usize & mask;
            while self.slots[i] != EMPTY {
                i = (i + 1) & mask;
            }
            self.slots[i] = s as u32;
        }
    }

    fn grow(&mut self) {
        let mut slots = vec![EMPTY; self.slots.len() << 1];
        let mask = slots.len() - 1;
        for (s, &h) in self.hashes.iter().enumerate() {
            let mut i = h as usize & mask;
            while slots[i] != EMPTY {
                i = (i + 1) & mask;
            }
            slots[i] = s as u32;
        }
        self.slots = slots;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncate_reuses_symbol_ids_and_rebuilds_lookup() {
        let mut s = Syms::default();
        let a = s.intern(b"alpha");
        let b = s.intern(b"beta");
        let c = s.intern(b"gamma");
        assert_eq!((a, b, c), (0, 1, 2));
        let mark = 2;
        s.truncate(mark);
        assert_eq!(s.len(), 2);
        assert_eq!(s.bytes(a), b"alpha");
        assert_eq!(s.bytes(b), b"beta");
        assert_eq!(s.intern(b"gamma"), 2, "a new symbol reuses the truncated suffix");
        assert_eq!(s.intern(b"alpha"), a, "remaining symbols keep their ids");
        assert_eq!(s.bytes(2), b"gamma");
    }
}
