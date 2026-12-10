//! A host's own state in a snapshot: the writer and reader it is given, after the VM's.

use super::*;

/// Where a host writes its own state into a snapshot, after the VM's: plain data, and the
/// roots it holds into the heap the snapshot keeps.
pub struct SnapshotWriter<'a> {
    pub(crate) writer: &'a mut Writer,
    pub(crate) heap: &'a crate::heap::Heap,
}

impl SnapshotWriter<'_> {
    #[inline]
    pub fn u8(&mut self, value: u8) {
        self.writer.u8(value);
    }
    #[inline]
    pub fn bool(&mut self, value: bool) {
        self.writer.bool(value);
    }
    #[inline]
    pub fn u32(&mut self, value: u32) {
        self.writer.u32(value);
    }
    #[inline]
    pub fn u64(&mut self, value: u64) {
        self.writer.u64(value);
    }
    #[inline]
    pub fn f64(&mut self, value: f64) {
        self.writer.f64(value);
    }
    #[inline]
    pub fn len(&mut self, value: usize) {
        self.writer.len(value);
    }
    #[inline]
    pub fn str(&mut self, text: &str) {
        self.writer.str(text);
    }
    #[inline]
    pub fn bytes(&mut self, bytes: &[u8]) {
        self.writer.bytes(bytes);
    }
    /// A root the host holds, which `SnapshotReader::root` gives back in the restored heap.
    #[inline]
    pub fn root(&mut self, root: crate::RootId) -> Result<(), String> {
        let (slot, generation) = self
            .heap
            .snapshot_root(root)
            .ok_or("a snapshot root belongs to another heap")?;
        self.writer.u32(slot);
        self.writer.u32(generation);
        Ok(())
    }
    #[inline]
    pub fn option_root(&mut self, root: Option<crate::RootId>) -> Result<(), String> {
        self.writer.bool(root.is_some());
        root.map_or(Ok(()), |root| self.root(root))
    }
    #[inline]
    pub fn weak_root(&mut self, root: &crate::HostWeakRoot) -> Result<(), String> {
        self.root(root.0)
    }
}

/// Where a host reads back what it wrote through `SnapshotWriter`.
pub struct SnapshotReader<'a, 'b> {
    pub(crate) reader: &'a mut Reader<'b>,
    pub(crate) heap: &'a crate::heap::Heap,
}

impl SnapshotReader<'_, '_> {
    #[inline]
    pub fn u8(&mut self) -> Result<u8, String> {
        self.reader.u8().map_err(|error| error.0)
    }
    #[inline]
    pub fn bool(&mut self) -> Result<bool, String> {
        self.reader.bool().map_err(|error| error.0)
    }
    #[inline]
    pub fn u32(&mut self) -> Result<u32, String> {
        self.reader.u32().map_err(|error| error.0)
    }
    #[inline]
    pub fn u64(&mut self) -> Result<u64, String> {
        self.reader.u64().map_err(|error| error.0)
    }
    #[inline]
    pub fn f64(&mut self) -> Result<f64, String> {
        self.reader.f64().map_err(|error| error.0)
    }
    // Reads a length prefix from the stream; the reader has no emptiness to report.
    #[allow(clippy::len_without_is_empty)]
    #[inline]
    pub fn len(&mut self) -> Result<usize, String> {
        self.reader.len().map_err(|error| error.0)
    }
    #[inline]
    pub fn string(&mut self) -> Result<String, String> {
        self.reader.string().map_err(|error| error.0)
    }
    #[inline]
    pub fn bytes(&mut self) -> Result<Vec<u8>, String> {
        self.reader
            .bytes()
            .map(<[u8]>::to_vec)
            .map_err(|error| error.0)
    }
    #[inline]
    pub fn root(&mut self) -> Result<crate::RootId, String> {
        let slot = self.u32()?;
        let generation = self.u32()?;
        self.heap
            .restored_root(slot, generation)
            .ok_or_else(|| "snapshot root is not live".into())
    }
    #[inline]
    pub fn option_root(&mut self) -> Result<Option<crate::RootId>, String> {
        if self.bool()? {
            self.root().map(Some)
        } else {
            Ok(None)
        }
    }
    #[inline]
    pub fn weak_root(&mut self) -> Result<crate::HostWeakRoot, String> {
        self.root().map(crate::HostWeakRoot)
    }
}
