//! Copies of short runs of units: a run of 2 to `SHORT_COPY_MAX` bytes is two overlapping words of
//! its width, a longer run is a memcpy. `Concrete`'s `copy_span` runs them in line.

use super::{CONCRETE_U64_BYTES, SHORT_COPY_MAX};

/// Bytes in a 32-bit word.
const CONCRETE_U32_BYTES: usize = 4;

/// A run of 2 to `SHORT_COPY_MAX` bytes: the widest overlapping word pair of the run's width.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) unsafe fn copy_overlapping_run(from: *const u8, to: *mut u8, bytes: usize) {
    // SAFETY: the caller's run of `bytes` is live and disjoint from the target, as `copy_span` requires.
    unsafe {
        if bytes >= CONCRETE_U64_BYTES {
            copy_overlapping_words::<u64>(from, to, bytes);
        } else if bytes >= CONCRETE_U32_BYTES {
            copy_overlapping_words::<u32>(from, to, bytes);
        } else {
            copy_overlapping_words::<u16>(from, to, bytes);
        }
    }
}

/// Two words of `T`, one at each end of the run, read before either is written.
#[cfg_attr(not(quench_unoptimized), inline(always))]
unsafe fn copy_overlapping_words<T: Copy>(from: *const u8, to: *mut u8, bytes: usize) {
    let tail = bytes - size_of::<T>();
    // SAFETY: both words lie inside the live run and the target span, as `copy_span` requires.
    unsafe {
        let (head, last) = (
            from.cast::<T>().read_unaligned(),
            from.add(tail).cast::<T>().read_unaligned(),
        );
        to.cast::<T>().write_unaligned(head);
        to.add(tail).cast::<T>().write_unaligned(last);
    }
}

/// The runs `copy_span` does not copy in line: the empty run, and a long one through memcpy.
#[cold]
#[inline(never)]
pub(super) unsafe fn copy_remaining_run(source: u64, target: u64, bytes: usize) {
    if bytes > SHORT_COPY_MAX {
        // SAFETY: the caller's runs are live and disjoint, as `copy_span` requires.
        unsafe { std::ptr::copy_nonoverlapping(source as *const u8, target as *mut u8, bytes) };
    }
}
