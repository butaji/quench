//! What a block kind must say to be memoized: its stable kind tag, its key, and a lossless
//! encoding of its ready value. Law (checked by `tests/laws.rs` for every implementor that is
//! `PartialEq`): `decode(encode(x)) == x`, and equal keys materialize equal values.

use crate::{Assumption, MemoKey};
use quench_stack::lazy::Block;

/// A block kind's stable tag in the store. Tags are never reused across engine builds that share
/// a store format; `Kind::TOMBSTONE` is reserved.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Kind(pub u16);

impl Kind {
    pub const TOMBSTONE: Kind = Kind(u16::MAX);
}

/// A stored entry could not be decoded. Only a store from a foreign writer produces it (the edge
/// checks engine and program); the memo then materializes as on a miss.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Corrupt;

/// Appends one entry's payload, and the keys of the child blocks it is composed of.
pub struct Encoder<'a> {
    pub(crate) bytes: &'a mut Vec<u8>,
    pub(crate) children: &'a mut Vec<MemoKey>,
}

impl Encoder<'_> {
    pub fn bytes(&mut self, bytes: &[u8]) {
        self.u32(bytes.len() as u32);
        self.bytes.extend_from_slice(bytes);
    }
    pub fn u32(&mut self, value: u32) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }
    pub fn u64(&mut self, value: u64) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }
    /// Names a child block by key; the decoder gets the same key back at the same position, and
    /// the child is stored as its own entry (once, however many parents share it).
    pub fn child(&mut self, key: MemoKey) {
        self.u32(self.children.len() as u32);
        self.children.push(key);
    }
}

/// Reads one entry's payload in the order it was written. Borrowed from the mapped store: decoding
/// copies only what the ready value owns.
pub struct Decoder<'a> {
    pub(crate) bytes: &'a [u8],
    pub(crate) children: &'a [MemoKey],
}

impl<'a> Decoder<'a> {
    fn take(&mut self, len: usize) -> Result<&'a [u8], Corrupt> {
        if self.bytes.len() < len {
            return Err(Corrupt);
        }
        let (head, rest) = self.bytes.split_at(len);
        self.bytes = rest;
        Ok(head)
    }
    pub fn u32(&mut self) -> Result<u32, Corrupt> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().map_err(|_| Corrupt)?))
    }
    pub fn u64(&mut self) -> Result<u64, Corrupt> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().map_err(|_| Corrupt)?))
    }
    pub fn bytes(&mut self) -> Result<&'a [u8], Corrupt> {
        let len = self.u32()? as usize;
        self.take(len)
    }
    pub fn child(&mut self) -> Result<MemoKey, Corrupt> {
        let index = self.u32()? as usize;
        self.children.get(index).copied().ok_or(Corrupt)
    }
}

/// A block kind the memo can keep across runs.
pub trait Persist: Block {
    const KIND: Kind;

    /// The key of the block `source` names, under the facts `ctx` holds. Computed at the edge where
    /// the block's source is known; never recomputed for a ready block.
    fn key(source: &Self::Source, ctx: &Self::Ctx<'_>) -> MemoKey;

    /// The observed assumptions `ready` relies on: what retires it when a mutation refutes one.
    fn assumptions(ready: &Self::Ready) -> Vec<Assumption>;

    fn encode(ready: &Self::Ready, out: &mut Encoder<'_>);

    /// Decodes a stored value. `ctx` is borrowed, so a corrupt entry still leaves it to build the
    /// block as on a miss. Decoding demands no child: children come back as cold cells.
    fn decode(input: &mut Decoder<'_>, ctx: &mut Self::Ctx<'_>) -> Result<Self::Ready, Corrupt>;
}
