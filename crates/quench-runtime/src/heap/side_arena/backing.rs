//! Stable storage for a typed side arena. Only a first allocation, native
//! address request or snapshot needs a range. A GC reader of an empty
//! arena never needs to reserve one.

use super::super::budget::{MetadataBudget, Reserved, TableKind};
use std::ptr::NonNull;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicPtr, Ordering};

pub(super) struct Backing<T> {
    owner: OnceLock<Option<Reserved<T>>>,
    // A run id already proves the range exists. Reads need only the base,
    // including on workers sharing a stopped heap.
    base: AtomicPtr<T>,
}

impl<T> Backing<T> {
    pub(super) fn new() -> Self {
        Self {
            owner: OnceLock::new(),
            base: AtomicPtr::new(NonNull::dangling().as_ptr()),
        }
    }

    /// A range is mapped in full. Checking its capacity suffices because
    /// the arena's high-water mark is already tracked by SideArena::top.
    pub(super) fn ensure(&self, count: usize) -> Option<*mut T> {
        let range = self
            .owner
            .get_or_init(|| {
                let range = MetadataBudget::reserve(TableKind::SideArena, 1 << 32, 1 << 16)?;
                self.base.store(range.base().as_ptr(), Ordering::Release);
                Some(range)
            })
            .as_ref()?;
        (count <= range.capacity()).then(|| range.base().as_ptr())
    }

    /// Before publication this is aligned but dangling. Only existing
    /// runs can be dereferenced. Empty readers carry no such runs.
    #[inline]
    pub(super) fn ptr(&self) -> *mut T {
        self.base.load(Ordering::Acquire)
    }
}
