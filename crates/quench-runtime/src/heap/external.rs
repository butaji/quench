use crate::heap::extras_arena::ExtrasRead;
use crate::heap::element_arena::ElementRead;
use super::element_arena::ElementArena;
use super::extras_arena::ExtrasArena;
use super::{Cell, Heap};

impl Cell {
    pub(super) fn external_bytes(&self) -> usize {
        match self {
            Self::ArrayBuffer { bytes, .. } => bytes.capacity(),
            _ => 0,
        }
    }

    /// The memory a cell owns beyond its slot, which allocation weight and live weight
    /// charge: external buffers. Array element storage is a record's (`array_payload_bytes`).
    pub(super) fn payload_bytes(&self) -> usize {
        self.external_bytes()
    }
}

/// Element storage an array owns.
#[inline]
pub(super) fn array_payload_bytes(
    array: &super::ArrayObject,
    extras: &impl ExtrasRead,
    arena: &impl ElementRead,
) -> usize {
    array
        .elements_if_backed(extras)
        .map_or(0, |elements| elements.allocated_bytes(arena))
}

impl Heap {
    /// Allocation, collection, peak and threshold counts, for the tests.
    #[quench_macros::test_visible]
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn stats(&self) -> (u64, u64, usize, usize, usize, usize) {
        (
            self.allocated as u64,
            self.collections,
            self.peak_live.max(self.live_slots()),
            self.peak_survivors,
            self.max_threshold,
            self.external_bytes,
        )
    }

    /// Records a buffer, Wasm memory or table resizing outside `alloc`. Growth counts toward
    /// the next collection like any other payload (TOD-125).
    pub(crate) fn adjust_external_bytes(&mut self, before: usize, after: usize) {
        match after.cmp(&before) {
            std::cmp::Ordering::Greater => {
                self.charge_external_growth(after - before);
                self.charge_payload_growth(after - before);
            }
            std::cmp::Ordering::Less => {
                self.external_bytes = self.external_bytes.saturating_sub(before - after)
            }
            std::cmp::Ordering::Equal => {}
        }
    }
}
