//! Address space handed out at the same addresses in every run of one binary: each anonymous
//! reservation the runtime makes takes the next range of `FIXED_SPACE_BASE` in request order
//! (`map_anonymous`). A run that reserves in the same order (an image's start, whose path the
//! image fixes) finds every reservation where an earlier run of the same image left it, so a
//! state saved from that run's memory can be mapped back at its own addresses. A range the
//! kernel refuses (taken, or a host that limits address space, such as Valgrind) falls back to
//! an address of the kernel's choice, which serves the run but breaks that guarantee.

use std::sync::atomic::{AtomicUsize, Ordering};

/// The first fixed address: far above a no-PIE executable, its heap and the default
/// `mmap` area's usual start, inside the 47-bit user address space.
const FIXED_SPACE_BASE: usize = 0x1000_0000_0000;
/// The end of the fixed space: the default `mmap` area grows down from below the stack, far
/// above this.
const FIXED_SPACE_END: usize = 0x5000_0000_0000;
/// Ranges start on this boundary, so a reservation's alignment never depends on its predecessor's
/// length.
#[cfg(target_os = "linux")]
const FIXED_ALIGN: usize = 2 << 20;

/// The next range's start.
static NEXT: AtomicUsize = AtomicUsize::new(FIXED_SPACE_BASE);
/// The next fixed range mapped with `flags`, or `None` when it lies past the fixed space or the
/// kernel refuses it; the range is taken either way.
///
/// # Safety
/// As `map_anonymous`.
#[cfg(target_os = "linux")]
unsafe fn map_next_fixed(
    length: usize,
    protection: libc::c_int,
    flags: libc::c_int,
) -> Option<*mut libc::c_void> {
    let span = length.div_ceil(FIXED_ALIGN) * FIXED_ALIGN;
    let start = NEXT.fetch_add(span, Ordering::Relaxed);
    if !start
        .checked_add(span)
        .is_some_and(|end| end <= FIXED_SPACE_END)
    {
        return None;
    }
    // SAFETY: a range the fixed space hands out once, where nothing is mapped yet.
    let granted = unsafe { super::span::fixed(start, length, protection, flags) };
    granted.then_some(start as *mut libc::c_void)
}

/// An anonymous private mapping of `length` bytes with `protection` and the extra `flags`
/// (`MAP_NORESERVE`), at the next fixed range where the kernel grants it; `MAP_FAILED` as
/// `mmap` answers when no address can be had.
///
/// # Safety
/// As `libc::mmap` with a null hint: the mapping aliases nothing the process holds.
pub unsafe fn map_anonymous(
    length: usize,
    protection: libc::c_int,
    flags: libc::c_int,
) -> *mut libc::c_void {
    #[cfg(target_os = "linux")]
    {
        // SAFETY: the caller's contract, as for `map_next_fixed`.
        if let Some(mapped) = unsafe { map_next_fixed(length, protection, flags) } {
            return mapped;
        }
    }
    // SAFETY: the caller's contract.
    unsafe { super::span::anon(length, protection, flags) }
}
