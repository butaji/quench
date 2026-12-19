//! The general arena and direct mappings: the blocks no size class and no adopted scratch arena
//! serves.
//!
//! `GENERAL` takes every block above a small class up to the largest buddy class (32 MiB), from
//! any thread. A larger block is a direct mapping of its own, unmapped when it is freed, so its
//! pages return at once. The direct mappings are listed in a fixed array, so allocating and
//! freeing one never allocates.

use std::alloc::Layout;
use std::ffi::c_void;
use std::ptr;
use std::sync::{Mutex, MutexGuard, PoisonError};

use super::buddy::BuddyArena;
use super::span;
use super::PAGE_BYTES;

/// Largest buddy class in `GENERAL` (256 KiB); larger requests use exact 4 KiB direct mappings.
const GENERAL_MAX_SHIFT: u32 = 18;
/// Return freed `GENERAL` blocks at or above 64 KiB immediately instead of stranding dirty pages.
const GENERAL_RETURN_ON_FREE_BYTES: usize = 64 * 1024;

/// The general arena: 16 GiB of address space, faulted by first touch, shared by every thread.
pub(crate) static GENERAL: BuddyArena =
    BuddyArena::with_limits(16 << 30, GENERAL_MAX_SHIFT, GENERAL_RETURN_ON_FREE_BYTES);

/// Direct mappings alive at once; a request past this is refused.
const DIRECT_CAPACITY: usize = 4096;

/// A direct mapping: the block handed out, and the mapping that holds it, `len` bytes from `base`.
/// The mapping is larger than the block when the block was over-aligned.
#[derive(Clone, Copy)]
struct DirectMap {
    block: usize,
    base: usize,
    len: usize,
}

const NO_MAP: DirectMap = DirectMap {
    block: 0,
    base: 0,
    len: 0,
};

struct Direct {
    maps: [DirectMap; DIRECT_CAPACITY],
    len: usize,
}

static DIRECT: Mutex<Direct> = Mutex::new(Direct {
    maps: [NO_MAP; DIRECT_CAPACITY],
    len: 0,
});

fn direct() -> MutexGuard<'static, Direct> {
    DIRECT.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A block of `layout` in a mapping of its own, zeroed, or null when the kernel refuses the
/// mapping or every entry is taken.
pub(crate) fn alloc_direct(layout: Layout) -> *mut u8 {
    let align = layout.align();
    // An over-aligned block needs up to `align` bytes of slack to find its start in the mapping.
    let slack = if align > PAGE_BYTES { align } else { 0 };
    let Some(len) = layout
        .size()
        .checked_next_multiple_of(PAGE_BYTES)
        .and_then(|rounded| rounded.checked_add(slack))
    else {
        return ptr::null_mut();
    };
    // SAFETY: a fresh anonymous mapping, used only as the block and its slack.
    let mapped =
        unsafe { span::anon(len, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_NORESERVE) };
    if mapped == libc::MAP_FAILED {
        return ptr::null_mut();
    }
    let base = mapped as usize;
    let block = (base + align - 1) & !(align - 1);
    let mut maps = direct();
    if maps.len == DIRECT_CAPACITY {
        drop(maps);
        // SAFETY: the mapping made above, which nothing else holds.
        unsafe { libc::munmap(mapped, len) };
        return ptr::null_mut();
    }
    let at = maps.len;
    maps.maps[at] = DirectMap { block, base, len };
    maps.len += 1;
    block as *mut u8
}

/// Unmaps `block` if it is a direct mapping's block, and returns whether it was.
pub(crate) fn free_direct(block: *mut u8) -> bool {
    let block = block as usize;
    let mut maps = direct();
    let len = maps.len;
    let Some(at) = maps.maps[..len].iter().position(|map| map.block == block) else {
        return false;
    };
    let freed = maps.maps[at];
    let last = maps.maps[len - 1];
    maps.maps[at] = last;
    maps.len = len - 1;
    drop(maps);
    // SAFETY: the mapping of a direct block, no longer listed.
    unsafe { libc::munmap(freed.base as *mut c_void, freed.len) };
    true
}
