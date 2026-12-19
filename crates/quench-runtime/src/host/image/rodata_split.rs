//! VMA splitting for cold read-only constant data (`.rodata`) when `userfaultfd` write protection
//! is unavailable. Keeps every page `PROT_READ` (no `-EFAULT` on syscalls, `fork()`-safe) while
//! alternating `MADV_NOHUGEPAGE` splits the VMA so `do_fault_around()` clamps to `RODATA_SPLIT_STRIDE_BYTES`.

use std::sync::atomic::{AtomicBool, Ordering};

const RODATA_SPLIT_STRIDE_BYTES: usize = 16 * 1024;
const RODATA_SPLIT_STEP_BYTES: usize = RODATA_SPLIT_STRIDE_BYTES * 2;
const RELRO_PREFIX_KEEP_BYTES: usize = 128 * 1024;
static SPLIT_DONE: AtomicBool = AtomicBool::new(false);

fn split_alternating(start: usize, end: usize) {
    let mut addr = start;
    while addr < end {
        let len = RODATA_SPLIT_STRIDE_BYTES.min(end - addr);
        // SAFETY: read-only main-image mapping; `MADV_NOHUGEPAGE` preserves `PROT_READ` and bytes.
        unsafe {
            libc::madvise(addr as *mut libc::c_void, len, libc::MADV_NOHUGEPAGE);
        }
        addr = addr.saturating_add(RODATA_SPLIT_STEP_BYTES);
    }
}

/// Splits the main executable's active `.rodata` (stopping before `.quench.stencils_ro`) and cold
/// `PT_GNU_RELRO` runs into alternating `MADV_NOHUGEPAGE` VMAs once per process when `userfaultfd`
/// write protection is absent.
pub fn split_cold_rodata() {
    if super::registration_active() || SPLIT_DONE.swap(true, Ordering::AcqRel) {
        return;
    }
    let page = super::page_size();
    let Some((ro_start, mut ro_end)) =
        super::main_load_segment(page, libc::PF_W | libc::PF_X, 0, false)
    else {
        return;
    };
    let stencils_start = super::stencils_ro_start();
    if stencils_start != 0 {
        ro_end = ro_end.min(stencils_start);
    }
    let marker = std::ptr::addr_of!(super::BOOTSTRAP_CONSTANTS_END) as usize;
    let split_start = marker.saturating_add(page).next_multiple_of(page).clamp(ro_start, ro_end);
    split_alternating(split_start, ro_end);
    let mut kept = RELRO_PREFIX_KEEP_BYTES;
    for &(start, end) in super::relro::unwritten_relro_pages() {
        let span = end.saturating_sub(start);
        if kept >= span {
            kept -= span;
            continue;
        }
        let cold_start = start.saturating_add(kept).next_multiple_of(page);
        kept = 0;
        if cold_start < end {
            split_alternating(cold_start, end);
        }
    }
}
