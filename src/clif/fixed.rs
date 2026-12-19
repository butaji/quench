//! A memory provider that lays the compiled code out at a fixed address: the module is compiled
//! where the image will be mapped, so its absolute references (the GOT the position-independent
//! code reads, calls into the host) are final and the bytes need no relocation at load.

use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use cranelift_jit::{BranchProtection, JITMemoryKind, JITMemoryProvider};
use cranelift_module::ModuleResult;

/// The region: `base`, its capacity, and how much of it the module has taken (shared with the caller).
pub struct Fixed {
    base: usize,
    capacity: usize,
    used: Arc<AtomicUsize>,
}

impl Fixed {
    /// Maps `capacity` bytes at `base` (failing if the range is taken) with the first `reserved`
    /// bytes left for the caller's header.
    pub fn map(base: usize, capacity: usize, reserved: usize) -> io::Result<(Fixed, Arc<AtomicUsize>)> {
        #[cfg(target_os = "linux")]
        let flags = libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_FIXED_NOREPLACE;
        #[cfg(not(target_os = "linux"))]
        let flags = libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_FIXED;
        let prot = libc::PROT_READ | libc::PROT_WRITE | libc::PROT_EXEC;
        // SAFETY: an anonymous mapping at an address the kernel refuses to take over.
        let p = unsafe { libc::mmap(base as *mut _, capacity, prot, flags, -1, 0) };
        if p == libc::MAP_FAILED || p as usize != base {
            return Err(io::Error::other(format!("cannot map {capacity} bytes at {base:#x}: {}", io::Error::last_os_error())));
        }
        let used = Arc::new(AtomicUsize::new(reserved));
        Ok((Fixed { base, capacity, used: used.clone() }, used))
    }
}

impl JITMemoryProvider for Fixed {
    fn allocate(&mut self, size: usize, align: u64, _kind: JITMemoryKind) -> io::Result<*mut u8> {
        let align = align.max(1) as usize;
        let at = self.used.load(Ordering::Relaxed).next_multiple_of(align);
        if at + size > self.capacity {
            return Err(io::Error::other("the image region is full"));
        }
        self.used.store(at + size, Ordering::Relaxed);
        Ok((self.base + at) as *mut u8)
    }

    unsafe fn free_memory(&mut self) {
        // SAFETY: the mapping `map` made.
        unsafe { libc::munmap(self.base as *mut _, self.capacity) };
    }

    fn finalize(&mut self, _branch_protection: BranchProtection) -> ModuleResult<()> {
        Ok(())
    }
}
