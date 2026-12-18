//! The subject a match reads: its units by position, as the bytes or code units it holds.
use super::*;

/// The subject a program matches: one unit per position.
pub(crate) trait Text {
    fn len(&self) -> usize;
    fn unit(&self, index: usize) -> u32;
    /// The units as bytes, for a subject of ASCII units.
    fn bytes(&self) -> Option<&[u8]>;
}

impl Text for [u8] {
    #[inline(always)]
    fn len(&self) -> usize {
        <[u8]>::len(self)
    }

    #[inline(always)]
    fn unit(&self, index: usize) -> u32 {
        u32::from(self[index])
    }

    #[inline]
    fn bytes(&self) -> Option<&[u8]> {
        Some(self)
    }
}

impl Text for [u16] {
    #[inline(always)]
    fn len(&self) -> usize {
        <[u16]>::len(self)
    }

    #[inline(always)]
    fn unit(&self, index: usize) -> u32 {
        u32::from(self[index])
    }

    fn bytes(&self) -> Option<&[u8]> {
        None
    }
}

impl Text for [Unit] {
    #[inline(always)]
    fn len(&self) -> usize {
        <[Unit]>::len(self)
    }

    #[inline]
    fn unit(&self, index: usize) -> u32 {
        self[index].value
    }

    fn bytes(&self) -> Option<&[u8]> {
        None
    }
}

/// Latin-1 units read as they stand: one byte per unit, whose value is the unit. Its bytes are
/// not UTF-8, so it offers no bytes to the ASCII fast paths.
#[derive(Clone, Copy)]
pub(crate) struct Latin1<'a>(pub(crate) &'a [u8]);

impl Text for Latin1<'_> {
    #[inline(always)]
    fn len(&self) -> usize {
        self.0.len()
    }

    #[inline(always)]
    fn unit(&self, index: usize) -> u32 {
        u32::from(self.0[index])
    }

    fn bytes(&self) -> Option<&[u8]> {
        None
    }
}
