//! VMA splitting for cold read-only constant data (`.rodata`) when `userfaultfd` write protection
//! is unavailable. Keeps every page `PROT_READ` (no `-EFAULT` on syscalls, `fork()`-safe) while
//! alternating `MADV_NOHUGEPAGE` splits the VMA so `do_fault_around()` clamps to `RODATA_SPLIT_STRIDE_BYTES`.

use std::sync::atomic::{AtomicBool, Ordering};

const RODATA_SPLIT_STRIDE_BYTES: usize = 16 * 1024;
const RODATA_SPLIT_STEP_BYTES: usize = RODATA_SPLIT_STRIDE_BYTES * 2;
static SPLIT_DONE: AtomicBool = AtomicBool::new(false);

/// Splits the main executable's `.rodata` segment past `BOOTSTRAP_CONSTANTS_END` into alternating
/// `MADV_NOHUGEPAGE` VMAs once per process when `userfaultfd` write protection is absent.
pub fn split_cold_rodata() {
    if super::registration_active() || SPLIT_DONE.swap(true, Ordering::AcqRel) {
        return;
    }
    let page = super::page_size();
    let Some((ro_start, ro_end)) =
        super::main_load_segment(page, libc::PF_W | libc::PF_X, 0, false)
    else {
        return;
    };
    let marker = std::ptr::addr_of!(super::BOOTSTRAP_CONSTANTS_END) as usize;
    let split_start = marker.saturating_add(page).next_multiple_of(page).clamp(ro_start, ro_end);
    let mut addr = split_start;
    while addr < ro_end {
        let len = RODATA_SPLIT_STRIDE_BYTES.min(ro_end - addr);
        // SAFETY: read-only main-image mapping; `MADV_NOHUGEPAGE` preserves `PROT_READ` and bytes.
        unsafe {
            libc::madvise(addr as *mut libc::c_void, len, libc::MADV_NOHUGEPAGE);
        }
        addr = addr.saturating_add(RODATA_SPLIT_STEP_BYTES);
    }
}
