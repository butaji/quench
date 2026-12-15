//! A startup snapshot: a VM's heap, realm and program store written after its host has
//! bootstrapped, and restored by a later process of the same build instead of bootstrapping
//! again (TOD-snapshot). Node's library modules, which every process evaluated at start,
//! then come back as the objects they built.
//!
//! The format keeps every identity space as it was: cell slots, record ids, atom ids, shape
//! ids and program ids are written at their indices and restored at the same ones, so a
//! `Value` is the same 64 bits after restore and no reference needs rewriting. Only the
//! Rust structures behind cells (boxed extras, owned element vectors, strings) are encoded
//! field by field, each by the module that defines it.
//!
//! A snapshot is an optimization: a state it cannot express (a suspended generator, a
//! pending job, WebAssembly, an object an embedder pinned) refuses the write, and the
//! process that wanted it bootstraps as before. Natives and host functions are written as
//! their indices, which are stable only within one build, so the header carries the
//! runtime's ABI fingerprint and the host keys the file by its own build identity.

/// Why a snapshot could not be written or read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotError(pub String);

impl SnapshotError {
    pub(crate) fn unsupported(what: &str) -> Self {
        Self(format!("snapshot cannot hold {what}"))
    }
}

impl std::fmt::Display for SnapshotError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl From<&str> for SnapshotError {
    fn from(text: &str) -> Self {
        Self(text.to_owned())
    }
}

impl From<String> for SnapshotError {
    fn from(text: String) -> Self {
        Self(text)
    }
}

pub type SnapshotResult<T> = Result<T, SnapshotError>;

/// In this format the transition slots hold branches only. Earlier snapshots
/// counted unshared children and cannot use the inline child as the sole index.
/// Version 3 opens the heap with an arena table, whose sections are page-aligned and mapped.
const MAGIC: &[u8; 8] = b"QUENCHS6";
/// The most items a decoded length reserves up front, so a corrupt length reserves little.
const MAX_PREALLOCATED_ITEMS: usize = 1 << 20;
/// The bytes a snapshot writer reserves before its first write: one mebibyte.
const WRITER_RESERVED_BYTES: usize = 1 << 20;

/// A snapshot's bytes as they are written. A writer that holds a heap also writes the roots
/// that heap holds (`root`).
pub struct Writer<'h> {
    bytes: Vec<u8>,
    heap: Option<&'h crate::heap::Heap>,
}

impl Default for Writer<'_> {
    fn default() -> Self {
        Self::new()
    }
}

impl<'h> Writer<'h> {
    /// A writer for a snapshot with no roots.
    pub fn new() -> Self {
        Self::start(None, MAGIC, crate::ResidualProgram::RUNTIME_ABI_FINGERPRINT)
    }

    /// A writer for a snapshot whose roots `heap` holds.
    pub fn with_heap(heap: &'h crate::heap::Heap) -> Self {
        Self::start(
            Some(heap),
            MAGIC,
            crate::ResidualProgram::RUNTIME_ABI_FINGERPRINT,
        )
    }

    /// A writer for another file format that uses this encoding: its bytes open with `magic` and
    /// the build `id`, which `Reader::with_header` checks.
    pub fn with_header(magic: &[u8; 8], id: u64) -> Self {
        Self::start(None, magic, id)
    }

    fn start(heap: Option<&'h crate::heap::Heap>, magic: &[u8; 8], id: u64) -> Self {
        let mut writer = Self {
            bytes: Vec::with_capacity(WRITER_RESERVED_BYTES),
            heap,
        };
        writer.bytes.extend_from_slice(magic);
        writer.u64(id);
        writer
    }

    pub fn finish(self) -> Vec<u8> {
        self.bytes
    }

    pub fn u8(&mut self, value: u8) {
        self.bytes.push(value);
    }

    pub fn bool(&mut self, value: bool) {
        self.u8(u8::from(value));
    }

    pub fn u16(&mut self, value: u16) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    pub fn u32(&mut self, value: u32) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    pub fn u64(&mut self, value: u64) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    pub fn i32(&mut self, value: i32) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    pub fn f64(&mut self, value: f64) {
        self.u64(value.to_bits());
    }

    /// A length or index, which a snapshot keeps below `u32::MAX`.
    pub fn len(&mut self, value: usize) {
        self.u32(u32::try_from(value).expect("snapshot lengths fit u32"));
    }

    /// A `Value`, as its bits: every heap index it names is restored at the same index.
    pub fn value(&mut self, value: crate::value::Value) {
        self.u64(value.to_bits());
    }

    pub fn values(&mut self, values: &[crate::value::Value]) {
        self.len(values.len());
        for value in values {
            self.value(*value);
        }
    }

    pub fn option_value(&mut self, value: Option<crate::value::Value>) {
        self.bool(value.is_some());
        if let Some(value) = value {
            self.value(value);
        }
    }

    pub fn bytes(&mut self, bytes: &[u8]) {
        self.len(bytes.len());
        self.bytes.extend_from_slice(bytes);
    }

    pub fn str(&mut self, text: &str) {
        self.bytes(text.as_bytes());
    }

    pub fn u16s(&mut self, units: &[u16]) {
        self.len(units.len());
        for unit in units {
            self.u16(*unit);
        }
    }

    pub fn u32s(&mut self, values: &[u32]) {
        self.len(values.len());
        for value in values {
            self.u32(*value);
        }
    }

    pub fn u64s(&mut self, values: &[u64]) {
        self.len(values.len());
        for value in values {
            self.u64(*value);
        }
    }

    /// Fixed-width records, which `Reader::records` reads back as one span.
    pub fn records<const WIDTH: usize>(
        &mut self,
        records: impl ExactSizeIterator<Item = [u8; WIDTH]>,
    ) {
        self.len(records.len());
        for record in records {
            self.bytes.extend_from_slice(&record);
        }
    }
}

/// A snapshot's bytes as they are read back. A reader that holds a heap resolves the roots
/// the snapshot names in it (`root`).
pub struct Reader<'a> {
    bytes: &'a [u8],
    cursor: usize,
    /// Given each stretch of read bytes once (`Host::kept_bytes_read`).
    release: Option<fn(&[u8])>,
    /// Where the bytes not yet given to `release` start.
    released: usize,
    /// The restored heap, once the reader has one (`with_heap`).
    heap: Option<&'a crate::heap::Heap>,
}

/// The read bytes a reader gathers before it gives them to its `release`: enough pages that
/// releasing costs a few system calls per snapshot megabyte.
const RELEASE_STRIDE: usize = 1 << 16;

impl<'a> Reader<'a> {
    /// A reader past the header, when the header is this build's, giving the bytes it has
    /// read to `release` as it goes.
    pub fn new(bytes: &'a [u8], release: Option<fn(&[u8])>) -> SnapshotResult<Self> {
        Self::with_header(
            bytes,
            release,
            MAGIC,
            crate::ResidualProgram::RUNTIME_ABI_FINGERPRINT,
        )
    }

    /// A reader past a header of `magic` and build `id` (`Writer::with_header`), giving the bytes
    /// it has read to `release` as it goes.
    pub fn with_header(
        bytes: &'a [u8],
        release: Option<fn(&[u8])>,
        magic: &[u8; 8],
        id: u64,
    ) -> SnapshotResult<Self> {
        let mut reader = Self {
            bytes,
            cursor: 0,
            release,
            released: 0,
            heap: None,
        };
        if reader.take(magic.len())? != magic {
            return Err(SnapshotError("unrecognized file header".into()));
        }
        if reader.u64()? != id {
            return Err(SnapshotError("file of another build".into()));
        }
        Ok(reader)
    }

    /// The same reader, resolving roots in `heap` from here on.
    pub fn with_heap<'h>(self, heap: &'h crate::heap::Heap) -> Reader<'h>
    where
        'a: 'h,
    {
        Reader {
            bytes: self.bytes,
            cursor: self.cursor,
            release: self.release,
            released: self.released,
            heap: Some(heap),
        }
    }

    pub fn finish(mut self) -> SnapshotResult<()> {
        self.release_through(self.cursor);
        (self.cursor == self.bytes.len())
            .then_some(())
            .ok_or_else(|| SnapshotError("trailing snapshot bytes".into()))
    }

    /// Gives the bytes read since the last release to `release`. A program's encoding, which
    /// its decoder reads past this reader's cursor (`skip`), goes once that decoder is done:
    /// when the next read follows.
    fn release_through(&mut self, end: usize) {
        if let Some(release) = self.release {
            release(&self.bytes[self.released..end]);
            self.released = end;
        }
    }

    #[inline]
    fn take(&mut self, len: usize) -> SnapshotResult<&'a [u8]> {
        if self.cursor - self.released >= RELEASE_STRIDE {
            self.release_through(self.cursor);
        }
        let end = self
            .cursor
            .checked_add(len)
            .ok_or_else(|| SnapshotError("snapshot overflow".into()))?;
        let bytes = self
            .bytes
            .get(self.cursor..end)
            .ok_or_else(|| SnapshotError("truncated snapshot".into()))?;
        self.cursor = end;
        Ok(bytes)
    }

    /// The next `N` bytes. Read without a call while the read stretch has not reached
    /// `RELEASE_STRIDE` (every fixed-width read of a snapshot is one of these), else through
    /// `take`, which releases the stretch and reports a truncated snapshot.
    #[inline(always)]
    fn array<const N: usize>(&mut self) -> SnapshotResult<[u8; N]> {
        if self.cursor - self.released < RELEASE_STRIDE
            && let Some(bytes) = self
                .bytes
                .get(self.cursor..)
                .and_then(<[u8]>::first_chunk::<N>)
        {
            self.cursor += N;
            return Ok(*bytes);
        }
        self.array_through_take()
    }

    #[inline(never)]
    fn array_through_take<const N: usize>(&mut self) -> SnapshotResult<[u8; N]> {
        Ok(self.take(N)?.try_into().expect("take returns N bytes"))
    }

    /// Read contiguous flags with one bounds check and one validity check.
    /// Returns a bitmask where bit `i` matches flag `i`; the wire representation
    /// remains one zero-or-one byte per flag.
    #[inline]
    pub(crate) fn flag_bits<const N: usize>(&mut self) -> SnapshotResult<u8> {
        const { assert!(N <= u8::BITS as usize) };
        let bytes = self.array::<N>()?;
        if bytes.iter().fold(0, |bits, byte| bits | byte) > u8::from(true) {
            return Err(SnapshotError("invalid snapshot flag".into()));
        }
        let mut bits = 0_u8;
        for (i, byte) in bytes.into_iter().enumerate() {
            bits |= byte << i;
        }
        Ok(bits)
    }
}

/// A list of `len` items, each read by `item`.
pub(crate) fn read_list<T>(
    reader: &mut Reader<'_>,
    mut item: impl FnMut(&mut Reader<'_>) -> SnapshotResult<T>,
) -> SnapshotResult<Vec<T>> {
    let len = reader.len()?;
    let mut items = Vec::with_capacity(len.min(MAX_PREALLOCATED_ITEMS));
    for _ in 0..len {
        items.push(item(reader)?);
    }
    Ok(items)
}

/// Writes and reads a fieldless enum as its position in `variants`: one list gives both
/// directions, so encoder and decoder cannot disagree.
macro_rules! snapshot_enum {
    ($name:ident: $ty:path { $($variant:ident),+ $(,)? }) => {
        pub(crate) mod $name {
            #[allow(unused_imports)]
            use super::*;
            const VARIANTS: &[$ty] = &[$(<$ty>::$variant),+];

            /// Every variant of the enum is listed: a variant added to the enum and not here is a
            /// compile error (non-exhaustive match), not a panic at the first snapshot that meets it.
            #[allow(dead_code)]
            fn every_variant_listed(value: $ty) {
                match value {
                    $(<$ty>::$variant)|+ => {}
                }
            }

            pub(crate) fn write(writer: &mut $crate::snapshot::Writer, value: $ty) {
                let position = VARIANTS
                    .iter()
                    .position(|variant| std::mem::discriminant(variant) == std::mem::discriminant(&value))
                    .expect("every variant is listed");
                writer.u8(position as u8);
            }

            pub(crate) fn read(reader: &mut $crate::snapshot::Reader<'_>) -> $crate::snapshot::SnapshotResult<$ty> {
                let position = reader.u8()? as usize;
                VARIANTS
                    .get(position)
                    .copied()
                    .ok_or_else(|| $crate::snapshot::SnapshotError(concat!("invalid snapshot ", stringify!($name)).into()))
            }
        }
    };
}
pub(crate) use snapshot_enum;

/// A type a snapshot writes and reads whole. Containers and primitives implement it here; a
/// struct implements it with `snap_struct!`, which destructures every field, so a field added
/// later does not compile until it is given a place in the snapshot.
pub trait Snap: Sized {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()>;
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self>;
}

/// `Snap` for a struct, field by field; every field must be listed.
/// A contiguous boolean prefix can be read as one validated batch.
#[macro_export]
macro_rules! snap_struct {
    ($ty:ty { $([$($flag:ident),+];)? $($field:ident),* $(,)? }) => {
        impl $crate::snapshot::Snap for $ty {
            fn snap(&self, writer: &mut $crate::snapshot::Writer) -> $crate::snapshot::SnapshotResult<()> {
                let Self { $($($flag,)*)? $($field),* } = self;
                $($( writer.bool(*$flag); )*)?
                $( $crate::snapshot::Snap::snap($field, writer)?; )*
                Ok(())
            }
            fn unsnap(reader: &mut $crate::snapshot::Reader<'_>) -> $crate::snapshot::SnapshotResult<Self> {
                $(
                    let mut flags = reader.flag_bits::<{ [$(stringify!($flag)),*].len() }>()?;
                    $(
                        let $flag = flags & 1 != 0;
                        flags >>= 1;
                    )*
                    let _ = flags;
                )?
                Ok(Self { $($($flag,)*)? $($field: $crate::snapshot::Snap::unsnap(reader)?),* })
            }
        }
    };
}
pub(crate) use snap_struct;

#[path = "snapshot/typed_reads.rs"]
mod typed_reads;

#[path = "snapshot/containers.rs"]
mod containers;

#[path = "snapshot/window.rs"]
mod window;
pub(crate) use window::Window;

#[path = "snapshot/mapped.rs"]
mod mapped;
pub use mapped::MappedImage;

#[path = "snapshot/arena_sections.rs"]
mod arena_sections;
pub(crate) use arena_sections::ArenaSection;

#[path = "snapshot/host.rs"]
mod host;

#[path = "snapshot/aot_image.rs"]
mod aot_image;

#[cfg(test)]
mod tests;
