//! The memo key: what a block was specialized from, and nothing else.

use crate::Digest;

/// The engine that built an entry. An entry from another engine build is never read: the store
/// drops the whole file at its edge (`Store::open`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct EngineId(pub Digest);

/// `(program, block, facts)`: the program's source digest, the block's own source (its span's
/// bytes and kind), and the digest of the facts it was specialized under (edge proofs and the
/// observed assumptions it relied on). The engine is the store's, not the key's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MemoKey {
    pub block: Digest,
    pub facts: Digest,
}

impl MemoKey {
    pub const BYTES: usize = 32;

    /// The key of a block composed of `children`, under `facts`: derived from the parts' keys, so
    /// composition adds no key of its own to maintain.
    pub fn composed(kind: u16, children: &[MemoKey], facts: Digest) -> Self {
        let mut parts = Vec::with_capacity(children.len() * 2 + 1);
        parts.push(Digest(u128::from(kind)));
        for child in children {
            parts.push(child.block);
            parts.push(child.facts);
        }
        Self { block: Digest::combine(&parts), facts }
    }

    pub fn to_bytes(self) -> [u8; Self::BYTES] {
        let mut bytes = [0u8; Self::BYTES];
        bytes[..16].copy_from_slice(&self.block.to_le_bytes());
        bytes[16..].copy_from_slice(&self.facts.to_le_bytes());
        bytes
    }

    pub fn from_bytes(bytes: [u8; Self::BYTES]) -> Self {
        let half = |range: core::ops::Range<usize>| {
            Digest::from_le_bytes(bytes[range].try_into().expect("16 bytes"))
        };
        Self { block: half(0..16), facts: half(16..32) }
    }
}
