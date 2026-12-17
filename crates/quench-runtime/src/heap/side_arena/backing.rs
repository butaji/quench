//! A native address can be published before any run exists. Interpreter
//! snapshots and stopped readers need only the range of existing runs.

use super::super::budget::{MetadataBudget, Reserved, TableKind};
use std::cell::Cell;
use std::sync::OnceLock;

pub(super) struct Backing<T> {
    owner: OnceLock<Option<Reserved<T>>>,
    // Only the mutator grows a range. A native address request can race
    // with a stopped reader, so it never writes the live projection.
    live: Cell<*mut T>,
}

impl<T> Backing<T> {
    pub(super) fn new() -> Self {
        Self {
            owner: OnceLock::new(),
            live: Cell::new(std::ptr::null_mut()),
        }
    }

    /// Native readers may retain this address across future allocations.
    pub(super) fn reserve(&self) -> Option<&Reserved<T>> {
        self.owner
            .get_or_init(|| MetadataBudget::reserve(TableKind::SideArena, 1 << 32, 1 << 16))
            .as_ref()
    }

    /// Only allocation and image restore grow the arena. Publish the base
    /// before handing out an id. The entire range is already mapped.
    pub(super) fn grow(&self, count: usize) -> Option<*mut T> {
        let range = self.reserve()?;
        if count > range.capacity() {
            return None;
        }
        let base = range.base().as_ptr();
        self.live.set(base);
        Some(base)
    }

    /// Zero before first growth. Only existing runs can be dereferenced.
    #[inline]
    pub(super) fn ptr(&self) -> *mut T {
        self.live.get()
    }

    /// Bytes reserved in the backing mapping once initialized, else zero.
    pub(super) fn reserved_bytes(&self) -> usize {
        self.owner
            .get()
            .and_then(|reserved| reserved.as_ref())
            .map_or(0, |reserved| reserved.capacity() * std::mem::size_of::<T>())
    }

    /// Byte pointer to the live reservation, or `None` before the first allocation.
    pub(super) fn base_ptr(&self) -> Option<*mut u8> {
        let ptr = self.live.get();
        (!ptr.is_null()).then(|| ptr.cast::<u8>())
    }
}
