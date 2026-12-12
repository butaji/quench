//! Shared OS code-memory primitives: host page size, Apple `MAP_JIT` write-window guards,
//! and AArch64 instruction-cache invalidation.

/// The system page size, which every code mapping and chunk is a multiple of.
pub fn page_bytes() -> usize {
    static PAGE: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    // SAFETY: `sysconf` has no preconditions.
    *PAGE.get_or_init(|| {
        usize::try_from(unsafe { libc::sysconf(libc::_SC_PAGESIZE) }).expect("page size")
    })
}

/// Runs `body` with this thread's view of `MAP_JIT` pages writable on Apple targets; other threads
/// keep executing, and write protection is restored even on unwind.
#[cfg(target_vendor = "apple")]
pub fn with_jit_write_access<T>(body: impl FnOnce() -> T) -> T {
    struct WriteProtectGuard;
    impl Drop for WriteProtectGuard {
        fn drop(&mut self) {
            // SAFETY: restores this thread's JIT write protection on return or unwind.
            unsafe { libc::pthread_jit_write_protect_np(1) };
        }
    }
    // SAFETY: toggles only this thread's JIT write protection, restored below.
    unsafe { libc::pthread_jit_write_protect_np(0) };
    let _guard = WriteProtectGuard;
    body()
}

/// Makes `bytes` just written at `code` visible to instruction fetch on this core. Data and
/// instruction caches are coherent on x86-64; on AArch64 a newly filled or patched block may hold
/// stale instructions until its lines are cleaned to the point of unification and invalidated.
pub fn flush_icache(code: *mut u8, bytes: usize) {
    #[cfg(all(target_arch = "aarch64", target_vendor = "apple"))]
    {
        unsafe extern "C" {
            fn sys_icache_invalidate(start: *mut std::ffi::c_void, len: usize);
        }
        // SAFETY: the executable range just filled.
        unsafe { sys_icache_invalidate(code.cast(), bytes) };
    }
    #[cfg(all(target_arch = "aarch64", not(target_vendor = "apple")))]
    aarch64::flush(code as usize, bytes);
    #[cfg(not(target_arch = "aarch64"))]
    let _ = (code, bytes);
}

#[cfg(all(target_arch = "aarch64", not(target_vendor = "apple")))]
mod aarch64 {
    /// `CTR_EL0` encodes each cache's line size as log2 of its words.
    const DMIN_LINE_SHIFT: u64 = 16;
    const LINE_FIELD_MASK: u64 = 0xf;
    /// Bytes in the words `CTR_EL0` counts a line in.
    const CTR_WORD_BYTES: usize = 4;

    pub(super) fn flush(start: usize, bytes: usize) {
        let ctr: u64;
        // SAFETY: `CTR_EL0` is readable at EL0 on Linux.
        unsafe { core::arch::asm!("mrs {}, ctr_el0", out(reg) ctr) };
        let data_line = CTR_WORD_BYTES << ((ctr >> DMIN_LINE_SHIFT) & LINE_FIELD_MASK);
        let instruction_line = CTR_WORD_BYTES << (ctr & LINE_FIELD_MASK);
        let end = start + bytes;
        for line in (start & !(data_line - 1)..end).step_by(data_line) {
            // SAFETY: cleans a readable line of the executable view.
            unsafe { core::arch::asm!("dc cvau, {}", in(reg) line) };
        }
        // SAFETY: barriers have no operands.
        unsafe { core::arch::asm!("dsb ish") };
        for line in (start & !(instruction_line - 1)..end).step_by(instruction_line) {
            // SAFETY: invalidates instruction lines of the executable view.
            unsafe { core::arch::asm!("ic ivau, {}", in(reg) line) };
        }
        // SAFETY: as above.
        unsafe { core::arch::asm!("dsb ish", "isb") };
    }
}
