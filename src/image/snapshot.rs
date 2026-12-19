//! Building an image: the startup runs with every allocation bumped into the reserved `.qdata`
//! range, and the range's used bytes, behind their header, are the image.

use super::alloc::ImageAlloc;
use super::arena::Arena;
use super::layout::{HEAP_START, Header, MAGIC, QDATA_BASE, QDATA_RESERVE};
use crate::vm::Vm;

const PROT_READ: i32 = 1;
const PROT_WRITE: i32 = 2;
const MAP_PRIVATE: i32 = 0x02;
#[cfg(target_os = "linux")]
const MAP_ANONYMOUS: i32 = 0x20;
#[cfg(target_os = "macos")]
const MAP_ANONYMOUS: i32 = 0x1000;
#[cfg(target_os = "linux")]
const MAP_NORESERVE: i32 = 0x4000;
#[cfg(target_os = "linux")]
const MAP_FIXED_NOREPLACE: i32 = 0x10_0000;
#[cfg(target_os = "macos")]
const MAP_FIXED: i32 = 0x0010;

unsafe extern "C" {
    fn mmap(addr: *mut u8, len: usize, prot: i32, flags: i32, fd: i32, off: i64) -> *mut u8;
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

/// The `.qdata` bytes of the VM `startup` builds, in place at `QDATA_BASE` for the rest of the
/// process. `alloc` must be the global allocator.
pub fn build(alloc: &ImageAlloc, startup: impl FnOnce() -> Result<Vm, String>) -> Result<&'static [u8], String> {
    reserve()?;
    let h = QDATA_BASE as *mut Header;
    // SAFETY: the reservation is mapped and starts with the header's room.
    let arena = unsafe { &raw mut (*h).arena };
    // SAFETY: as above; the arena is written before it is served.
    unsafe { arena.write(Arena::new(HEAP_START, QDATA_BASE + QDATA_RESERVE)) };
    alloc.serve(arena);
    let vm = startup().map(|vm| Box::into_raw(Box::new(vm)));
    alloc.serve(std::ptr::null_mut());
    let vm = vm?;
    // SAFETY: the header's other fields, written once the arena is done.
    unsafe {
        (&raw mut (*h).magic).write(MAGIC);
        (&raw mut (*h).abi).write(super::imports::ABI);
        (&raw mut (*h).vm).write(vm);
        Ok(std::slice::from_raw_parts(QDATA_BASE as *const u8, (*arena).top - QDATA_BASE))
    }
}
