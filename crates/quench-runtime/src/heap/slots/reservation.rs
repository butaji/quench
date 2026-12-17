//! Virtual reservation and slab-by-slab page protection for Unix `SlotArena`.

use super::{SLOTS_PER_SLAB, Slot};
use std::ptr::NonNull;

/// An anonymous mapping holding `reserved` slots, the first `accessible` of them readable
/// and writable.
pub(super) struct Reservation {
    pub(super) base: NonNull<Slot>,
    pub(super) reserved: usize,
    pub(super) accessible: usize,
}

/// The smallest reservation tried when the address space refuses a larger one; a heap
/// that outgrows the reservation it obtained reaches the cell limit there.
const MINIMUM_RESERVED_SLOTS: usize = SLOTS_PER_SLAB * 16;

impl Reservation {
    /// Reserves room for `wanted` slots, halving the request while the system refuses it.
    pub(super) fn new(wanted: usize) -> Self {
        let mut reserved = wanted.next_multiple_of(SLOTS_PER_SLAB);
        loop {
            let bytes = reserved * size_of::<Slot>();
            // SAFETY: an anonymous private mapping with no access touches no existing memory.
            let base = unsafe {
                quench_alloc::map_anonymous(bytes, libc::PROT_NONE, libc::MAP_NORESERVE)
            };
            if base != libc::MAP_FAILED {
                return Self {
                    base: NonNull::new(base.cast()).expect("mmap returned a mapping"),
                    reserved,
                    accessible: 0,
                };
            }
            assert!(
                reserved > MINIMUM_RESERVED_SLOTS,
                "heap slot reservation failed"
            );
            reserved = (reserved >> 1).next_multiple_of(SLOTS_PER_SLAB);
        }
    }

    /// Makes the next slab readable and writable.  // AUDIT(TOD-2541 #67) open work order (do it, then delete this comment; never delete it unfixed): Drop the second legacy slot space: ordinary objects live only in record space, so this extend and its 2^25 cap go away.
    pub(super) fn extend(&mut self) {
        assert!(
            self.accessible < self.reserved,
            "legacy slots exhausted: a heap holds 2^25 legacy slots"
        );
        let bytes = SLOTS_PER_SLAB * size_of::<Slot>();
        // SAFETY: the slab lies inside the reservation, after every accessible slot.
        let result = unsafe {
            libc::mprotect(
                self.base.as_ptr().add(self.accessible).cast(),
                bytes,
                libc::PROT_READ | libc::PROT_WRITE,
            )
        };
        assert_eq!(result, 0, "heap slot commit failed");
        self.accessible += SLOTS_PER_SLAB;
    }
}

impl Drop for Reservation {
    fn drop(&mut self) {
        // SAFETY: the mapping is this reservation's own and no slot outlives it.
        unsafe {
            libc::munmap(self.base.as_ptr().cast(), self.reserved * size_of::<Slot>());
        }
    }
}
