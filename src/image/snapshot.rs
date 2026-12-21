//! Building an image: the startup runs with every allocation bumped into the reserved `.qdata`
//! range, and the range's used bytes, behind their header, are the image.

use super::alloc::ImageAlloc;
use super::arena::Arena;
use super::layout::{HEAP_START, Header, MAGIC, QDATA_BASE, QDATA_RESERVE};
use crate::vm::Vm;

pub(crate) const PROT_READ: i32 = 1;
pub(crate) const PROT_WRITE: i32 = 2;
pub(crate) const MAP_PRIVATE: i32 = 0x02;
#[cfg(target_os = "linux")]
pub(crate) const MAP_ANONYMOUS: i32 = 0x20;
#[cfg(target_os = "macos")]
pub(crate) const MAP_ANONYMOUS: i32 = 0x1000;
#[cfg(target_os = "linux")]
pub(crate) const MAP_NORESERVE: i32 = 0x4000;
#[cfg(target_os = "linux")]
const MAP_FIXED_NOREPLACE: i32 = 0x10_0000;
#[cfg(target_os = "macos")]
const MAP_FIXED: i32 = 0x0010;

unsafe extern "C" {
    pub(crate) fn mmap(addr: *mut u8, len: usize, prot: i32, flags: i32, fd: i32, off: i64) -> *mut u8;
}

/// Reserves the `.qdata` range in this process (zero pages, committed as they are touched).
fn reserve() -> Result<(), String> {
    #[cfg(target_os = "linux")]
    let flags = MAP_PRIVATE | MAP_ANONYMOUS | MAP_NORESERVE | MAP_FIXED_NOREPLACE;
    #[cfg(target_os = "macos")]
    let flags = MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED;
    // SAFETY: a fixed anonymous mapping for the `.qdata` snapshot range.
    let p = unsafe { mmap(QDATA_BASE as *mut u8, QDATA_RESERVE, PROT_READ | PROT_WRITE, flags, -1, 0) };
    if p as usize == QDATA_BASE { Ok(()) } else { Err(format!("image: cannot reserve .qdata at {QDATA_BASE:#x}")) }
}

/// Runs `f` with `alloc` served from a fresh arena in the `.qdata` range, the allocator an image's
/// startup runs on, and the system allocator again after it. A bootstrap run with no image builds
/// its startup heap this way; when the range cannot be reserved, `f` runs on the system allocator.
pub fn in_fresh_arena<T>(alloc: &ImageAlloc, f: impl FnOnce() -> T) -> T {
    if reserve().is_err() {
        return f();
    }
    let h = QDATA_BASE as *mut Header;
    // SAFETY: the reservation is mapped and starts with the header's room; the arena is written
    // before it is served.
    let arena = unsafe { &raw mut (*h).arena };
    unsafe { arena.write(Arena::new(HEAP_START, QDATA_BASE + QDATA_RESERVE)) };
    alloc.serve(arena);
    let r = f();
    alloc.serve(std::ptr::null_mut());
    r
}

/// The `.qdata` bytes of the VM `startup` builds, in place at `QDATA_BASE` for the rest of the
/// process. `alloc` must be the global allocator.
pub fn build<A>(alloc: &ImageAlloc<A>, startup: impl FnOnce() -> Result<(Vm, crate::value::Value), String>) -> Result<&'static [u8], String> {
    reserve()?;
    let h = QDATA_BASE as *mut Header;
    // SAFETY: the reservation is mapped and starts with the header's room.
    let arena = unsafe { &raw mut (*h).arena };
    // SAFETY: as above; the arena is written before it is served.
    unsafe { arena.write(Arena::new(HEAP_START, QDATA_BASE + QDATA_RESERVE)) };
    alloc.serve(arena);
    let result = startup().map(|(mut vm, compiler)| {
        vm.collect();
        vm.prepare_image();
        // The dead object bytes of the collected heap and the dead blocks of the image arena
        // become zero pages: the image holds neither, and mapping it touches neither.
        vm.heap.arena.zero_free_for_image();
        (Box::into_raw(Box::new(vm)), compiler)
    });
    if result.is_ok() {
        // SAFETY: the reservation stays mapped for this process; no allocation is served after
        // this, so the free lists stay empty and the zeroed blocks stay zero.
        unsafe { (*arena).zero_free() };
    }
    alloc.serve(std::ptr::null_mut());
    let (vm, compiler) = result?;
    if !super::imports::only_imports() {
        return Err("image: the startup made a native that is not an import (add it to imports::GROUPS)".into());
    }
    // SAFETY: the header's other fields, written once the arena is done.
    unsafe {
        (&raw mut (*h).magic).write(MAGIC);
        (&raw mut (*h).abi).write(super::imports::ABI);
        (&raw mut (*h).compiler).write(compiler);
        (&raw mut (*h).vm).write(vm);
        Ok(std::slice::from_raw_parts(QDATA_BASE as *const u8, (*arena).top - QDATA_BASE))
    }
}
