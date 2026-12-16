//! The store file's byte layout. Little endian; every offset is from the file start.
//!
//! ```text
//! header   magic "QMEM" | version u32 | engine 16 | program 16
//! entries  per entry: kind u16 | children u16 | assumptions u32 | payload u32 | key 32 |
//!          children n*32 | assumptions n*(dep u64, observed u64) | payload
//! index    count u32 | per entry: key 32 | kind u16 | pad u16 | offset u64, sorted by (key, kind)
//! order    count u32 | entry ordinal u32 each
//! tombs    count u32 | dep u64 each
//! trailer  index u64 | order u64 | tombs u64 | "QEND" | version u32
//! ```
//!
//! Reading is checked: `Layout::open` validates every offset, count and entry extent once, so
//! the accessors that follow can trust the bytes. Writing is infallible apart from the `u16` and
//! `u32` widths of a single block, which no program reaches.

use super::EntryId;
use crate::assume::{Assumption, DepId};
use crate::digest::Digest;
use crate::key::{EngineId, MemoKey};
use crate::persist::Kind;
use std::ops::Range;

pub const VERSION: u32 = 1;
const MAGIC: [u8; 4] = *b"QMEM";
const END: [u8; 4] = *b"QEND";
const HEADER: usize = 40;
const TRAILER: usize = 32;
const ENTRY_HEADER: usize = 44;
const INDEX_RECORD: usize = 44;
const KEY: usize = MemoKey::BYTES;
const ASSUMPTION: usize = 16;

/// One record of the sorted index: an entry's key and kind, and where its extent starts.
pub struct IndexRecord {
    pub key: [u8; KEY],
    pub kind: u16,
    pub offset: usize,
}

/// One stored entry, borrowed from the file.
pub struct Entry<'a> {
    pub start: usize,
    pub end: usize,
    pub kind: Kind,
    pub key: MemoKey,
    pub children: &'a [u8],
    pub assumptions: &'a [u8],
    pub payload: &'a [u8],
}

impl<'a> Entry<'a> {
    /// The entry at `start`, which must end by `limit`.
    fn parse(bytes: &'a [u8], start: usize, limit: usize) -> Option<Self> {
        let mut reader = Reader {
            bytes: bytes.get(..limit)?,
            at: start,
        };
        let kind = Kind(reader.u16()?);
        let child_count = usize::from(reader.u16()?);
        let assumption_count = reader.u32()? as usize;
        let payload_len = reader.u32()? as usize;
        let key = reader.key()?;
        let children = reader.take(child_count.checked_mul(KEY)?)?;
        let assumptions = reader.take(assumption_count.checked_mul(ASSUMPTION)?)?;
        let payload = reader.take(payload_len)?;
        Some(Self {
            start,
            end: reader.at,
            kind,
            key,
            children,
            assumptions,
            payload,
        })
    }
}

/// Where the sections of a checked file are. Copies: the bytes stay with the mapping.
#[derive(Clone, Copy, Debug)]
pub struct Layout {
    pub count: usize,
    index: usize,
    order: usize,
    tombs: usize,
}

impl Layout {
    /// The layout of `bytes` if it is a store file of this engine and program, with every entry
    /// and section inside the file. Anything else is `None`.
    pub fn open(bytes: &[u8], engine: EngineId, program: Digest) -> Option<Self> {
        let layout = Self::locate(bytes, engine, program)?;
        layout.check(bytes)?;
        Some(layout)
    }

    /// The bytes of the index section, for advice.
    pub fn index_span(&self) -> Range<usize> {
        self.index..self.order
    }

    pub fn record(&self, bytes: &[u8], index: usize) -> Option<IndexRecord> {
        let mut reader = Reader {
            bytes,
            at: self.index + 4 + index * INDEX_RECORD,
        };
        let key = reader.word::<KEY>()?;
        let kind = reader.u16()?;
        reader.take(2)?;
        let offset = usize::try_from(reader.u64()?).ok()?;
        Some(IndexRecord { key, kind, offset })
    }

    /// The entry at index position `index`: its record's kind and key must match its header.
    pub fn entry<'a>(&self, bytes: &'a [u8], index: usize) -> Option<Entry<'a>> {
        let record = self.record(bytes, index)?;
        if !(HEADER..self.index).contains(&record.offset) {
            return None;
        }
        let entry = Entry::parse(bytes, record.offset, self.index)?;
        (entry.kind.0 == record.kind && entry.key.to_bytes() == record.key).then_some(entry)
    }

    /// The first-use order the last run recorded, as entry ids.
    pub fn order(&self, bytes: &[u8]) -> Vec<EntryId> {
        body(bytes, self.order, 4)
            .chunks_exact(4)
            .map(|c| EntryId(le_u32(c)))
            .collect()
    }

    pub fn tombstones(&self, bytes: &[u8]) -> Vec<DepId> {
        body(bytes, self.tombs, 8)
            .chunks_exact(8)
            .map(|c| DepId(le_u64(c)))
            .collect()
    }

    fn locate(bytes: &[u8], engine: EngineId, program: Digest) -> Option<Self> {
        let mut head = Reader { bytes, at: 0 };
        if head.word::<4>()? != MAGIC || head.u32()? != VERSION {
            return None;
        }
        if head.word::<16>()? != engine.0.to_le_bytes()
            || head.word::<16>()? != program.to_le_bytes()
        {
            return None;
        }
        let trailer = bytes
            .len()
            .checked_sub(TRAILER)
            .filter(|at| *at >= HEADER)?;
        let mut tail = Reader { bytes, at: trailer };
        let index = usize::try_from(tail.u64()?).ok()?;
        let order = usize::try_from(tail.u64()?).ok()?;
        let tombs = usize::try_from(tail.u64()?).ok()?;
        if tail.word::<4>()? != END || tail.u32()? != VERSION {
            return None;
        }
        if !(HEADER <= index && index <= order && order <= tombs && tombs <= trailer) {
            return None;
        }
        let count = counted(bytes, index, INDEX_RECORD, order)?;
        counted(bytes, order, 4, tombs)?;
        counted(bytes, tombs, 8, trailer)?;
        Some(Self {
            count,
            index,
            order,
            tombs,
        })
    }

    /// Every entry's record and header are sound, records are strictly sorted by (key, kind), and
    /// the order names only entries.
    fn check(&self, bytes: &[u8]) -> Option<()> {
        let mut previous: Option<([u8; KEY], u16)> = None;
        for index in 0..self.count {
            let record = self.record(bytes, index)?;
            let here = (record.key, record.kind);
            if previous.is_some_and(|last| last >= here) {
                return None;
            }
            previous = Some(here);
            self.entry(bytes, index)?;
        }
        self.order(bytes)
            .iter()
            .all(|id| (id.0 as usize) < self.count)
            .then_some(())
    }
}

/// The keys of an entry's children, as its `children` bytes lay them out.
pub fn keys(bytes: &[u8]) -> impl Iterator<Item = MemoKey> + '_ {
    bytes
        .chunks_exact(KEY)
        .map(|c| MemoKey::from_bytes(c.try_into().unwrap_or_default()))
}

/// The assumptions of an entry, as its `assumptions` bytes lay them out.
pub fn assumptions(bytes: &[u8]) -> impl Iterator<Item = Assumption> + '_ {
    bytes.chunks_exact(ASSUMPTION).map(|c| Assumption {
        dep: DepId(le_u64(&c[..8])),
        observed: le_u64(&c[8..]),
    })
}

pub fn write_header(out: &mut Vec<u8>, engine: EngineId, program: Digest) {
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&VERSION.to_le_bytes());
    out.extend_from_slice(&engine.0.to_le_bytes());
    out.extend_from_slice(&program.to_le_bytes());
}

/// Appends one entry's extent: its header, children, assumptions and payload.
pub fn write_entry(
    out: &mut Vec<u8>,
    kind: Kind,
    key: MemoKey,
    children: &[MemoKey],
    assumptions: &[Assumption],
    payload: &[u8],
) {
    let child_count =
        u16::try_from(children.len()).expect("a block names at most u16::MAX children");
    let assumption_count =
        u32::try_from(assumptions.len()).expect("an entry has fewer than 2^32 assumptions");
    let payload_len = u32::try_from(payload.len()).expect("a payload is under 4 GiB");
    out.extend_from_slice(&kind.0.to_le_bytes());
    out.extend_from_slice(&child_count.to_le_bytes());
    out.extend_from_slice(&assumption_count.to_le_bytes());
    out.extend_from_slice(&payload_len.to_le_bytes());
    out.extend_from_slice(&key.to_bytes());
    for child in children {
        out.extend_from_slice(&child.to_bytes());
    }
    for assumption in assumptions {
        out.extend_from_slice(&assumption.dep.0.to_le_bytes());
        out.extend_from_slice(&assumption.observed.to_le_bytes());
    }
    out.extend_from_slice(payload);
}

/// Appends the index, order and tombstone sections, then the trailer that locates them.
pub fn write_sections(
    out: &mut Vec<u8>,
    records: &[IndexRecord],
    order: &[u32],
    tombstones: &[DepId],
) {
    let index = out.len() as u64;
    out.extend_from_slice(&count(records.len()).to_le_bytes());
    for record in records {
        out.extend_from_slice(&record.key);
        out.extend_from_slice(&record.kind.to_le_bytes());
        out.extend_from_slice(&[0, 0]);
        out.extend_from_slice(&(record.offset as u64).to_le_bytes());
    }
    let order_at = out.len() as u64;
    out.extend_from_slice(&count(order.len()).to_le_bytes());
    for id in order {
        out.extend_from_slice(&id.to_le_bytes());
    }
    let tombs_at = out.len() as u64;
    out.extend_from_slice(&count(tombstones.len()).to_le_bytes());
    for dep in tombstones {
        out.extend_from_slice(&dep.0.to_le_bytes());
    }
    out.extend_from_slice(&index.to_le_bytes());
    out.extend_from_slice(&order_at.to_le_bytes());
    out.extend_from_slice(&tombs_at.to_le_bytes());
    out.extend_from_slice(&END);
    out.extend_from_slice(&VERSION.to_le_bytes());
}

fn count(len: usize) -> u32 {
    u32::try_from(len).expect("a store holds fewer than 2^32 entries")
}

/// Reads sequentially from `at`, failing (never panicking) past the end of `bytes`.
struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, len: usize) -> Option<&'a [u8]> {
        let end = self.at.checked_add(len)?;
        let out = self.bytes.get(self.at..end)?;
        self.at = end;
        Some(out)
    }

    fn word<const N: usize>(&mut self) -> Option<[u8; N]> {
        self.take(N)?.try_into().ok()
    }

    fn u16(&mut self) -> Option<u16> {
        self.word().map(u16::from_le_bytes)
    }

    fn u32(&mut self) -> Option<u32> {
        self.word().map(u32::from_le_bytes)
    }

    fn u64(&mut self) -> Option<u64> {
        self.word().map(u64::from_le_bytes)
    }

    fn key(&mut self) -> Option<MemoKey> {
        self.word().map(MemoKey::from_bytes)
    }
}

/// The count of the section at `at`, if its `count` units end by `limit`.
fn counted(bytes: &[u8], at: usize, unit: usize, limit: usize) -> Option<usize> {
    let len = Reader { bytes, at }.u32()? as usize;
    let end = len.checked_mul(unit)?.checked_add(at + 4)?;
    (end <= limit).then_some(len)
}

/// The units of the section at `at`, after its count; empty if the section is not there.
fn body(bytes: &[u8], at: usize, unit: usize) -> &[u8] {
    let len = Reader { bytes, at }.u32().unwrap_or(0) as usize;
    bytes.get(at + 4..at + 4 + len * unit).unwrap_or_default()
}

fn le_u32(bytes: &[u8]) -> u32 {
    u32::from_le_bytes(bytes.try_into().unwrap_or_default())
}

fn le_u64(bytes: &[u8]) -> u64 {
    u64::from_le_bytes(bytes.try_into().unwrap_or_default())
}
