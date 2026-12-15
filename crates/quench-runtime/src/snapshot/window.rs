//! The window of a snapshot's bytes that a restored program keeps for its records decoded on first
//! read, and the reader's position and skip.

use super::*;

/// Part of a snapshot's bytes, which a restored program keeps for its records decoded on first
/// read (`crate::KeptBytes`).
pub(crate) struct Window {
    bytes: crate::KeptBytes,
    start: usize,
    len: usize,
}

impl Window {
    #[inline]
    pub(crate) fn new(bytes: crate::KeptBytes, start: usize, len: usize) -> SnapshotResult<Self> {
        let total = (*bytes).as_ref().len();
        if start.checked_add(len).is_none_or(|end| end > total) {
            return Err(SnapshotError("snapshot window outside its bytes".into()));
        }
        Ok(Self { bytes, start, len })
    }
}

impl AsRef<[u8]> for Window {
    fn as_ref(&self) -> &[u8] {
        &(*self.bytes).as_ref()[self.start..self.start + self.len]
    }
}

impl<'a> Reader<'a> {
    /// The reader's position in its bytes.
    #[inline]
    pub(crate) fn position(&self) -> usize {
        self.wire.position()
    }

    /// Moves past `len` bytes another reader decodes (a program's encoding).
    #[inline]
    pub(crate) fn skip(&mut self, len: usize) -> SnapshotResult<()> {
        self.take(len).map(drop)
    }
}
