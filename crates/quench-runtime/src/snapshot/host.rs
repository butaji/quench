//! The heap roots a snapshot keeps: a root the restored heap holds is written as its table
//! slot and generation, and read back as the root those name in the restored heap.

use super::*;

impl Writer<'_> {
    /// A root the heap holds, which the reader gives back in the restored heap.
    pub fn root(&mut self, root: crate::RootId) -> SnapshotResult<()> {
        let heap = self
            .heap
            .ok_or_else(|| SnapshotError("snapshot root written without a heap".into()))?;
        let (slot, generation) = heap
            .snapshot_root(root)
            .ok_or_else(|| SnapshotError("a snapshot root belongs to another heap".into()))?;
        self.u32(slot);
        self.u32(generation);
        Ok(())
    }

    pub fn option_root(&mut self, root: Option<crate::RootId>) -> SnapshotResult<()> {
        self.bool(root.is_some());
        root.map_or(Ok(()), |root| self.root(root))
    }

    pub fn weak_root(&mut self, root: &crate::HostWeakRoot) -> SnapshotResult<()> {
        self.root(root.0)
    }
}

impl Reader<'_> {
    pub fn root(&mut self) -> SnapshotResult<crate::RootId> {
        let slot = self.u32()?;
        let generation = self.u32()?;
        let heap = self
            .heap
            .ok_or_else(|| SnapshotError("snapshot root read without a heap".into()))?;
        heap.restored_root(slot, generation)
            .ok_or_else(|| SnapshotError("snapshot root is not live".into()))
    }

    pub fn option_root(&mut self) -> SnapshotResult<Option<crate::RootId>> {
        if self.bool()? {
            self.root().map(Some)
        } else {
            Ok(None)
        }
    }

    pub fn weak_root(&mut self) -> SnapshotResult<crate::HostWeakRoot> {
        self.root().map(crate::HostWeakRoot)
    }
}

impl Snap for crate::RootId {
    fn snap(&self, writer: &mut Writer<'_>) -> SnapshotResult<()> {
        writer.root(*self)
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        reader.root()
    }
}

impl Snap for crate::HostWeakRoot {
    fn snap(&self, writer: &mut Writer<'_>) -> SnapshotResult<()> {
        writer.weak_root(self)
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        reader.weak_root()
    }
}
