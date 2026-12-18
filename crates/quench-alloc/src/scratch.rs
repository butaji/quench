//! The compile arena: an adopting thread's blocks above the small classes come from `SCRATCH`.
//!
//! A compile allocates megabytes of Cranelift scratch. Served by glibc, those blocks fragment its
//! malloc arena, and `malloc_trim` (or glibc's own trimming) then advises every free run with its
//! own `madvise(MADV_DONTNEED)`: each one a cross-CPU TLB shootdown that interrupts the program's
//! thread (V8-v7 earley-boyer, JIT, x86_64: ~7,500 calls against ~385 without the generator,
//! about 2,300 of them from the generator's per-compile release).
//!
//! A freed block joins its class's free blocks, and the next request of the class reuses its
//! pages with no system call. `release_phase` returns the free pages once per idle period. Any
//! thread may free a block of the arena; only adopting threads take blocks from it.

use std::cell::Cell;

use super::buddy::BuddyArena;

/// The arena adopting threads take blocks from: 1 GiB, faulted by first touch. A compile's
/// scratch peaked near 100 MB on the largest bodies; past this the general arena serves.
pub(crate) static SCRATCH: BuddyArena = BuddyArena::new(1 << 30);

thread_local! {
    static ADOPTED: Cell<bool> = const { Cell::new(false) };
}

/// Makes the calling thread's blocks above the small classes come from `SCRATCH`.
pub fn adopt() {
    let _ = ADOPTED.try_with(|adopted| adopted.set(true));
}

/// Ends the calling thread's adoption: its later blocks come from the general arena again, and
/// blocks it took stay in `SCRATCH` until freed.
pub fn leave() {
    let _ = ADOPTED.try_with(|adopted| adopted.set(false));
}

/// Whether the calling thread's blocks above the small classes come from `SCRATCH`.
pub fn adopted() -> bool {
    ADOPTED.try_with(Cell::get).unwrap_or(false)
}

/// Returns `SCRATCH`'s free pages to the kernel (`BuddyArena::release`).
pub fn release_phase() {
    SCRATCH.release();
}
