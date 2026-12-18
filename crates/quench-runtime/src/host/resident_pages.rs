//! Process memory boundaries for every frontend. Startup owns process policy,
//! phase owns code lifetimes, pacing and pressure decide when work can be
//! reclaimed, and the image and allocator modules own platform operations.

mod allocator;
mod compile;
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
mod darwin;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod pacing;
mod phase;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod pressure;
mod startup;

pub use crate::host::NativeCompilationBoundary as NativeCompilation;
pub use allocator::configure_main_allocator;
#[cfg(feature = "native-execution")]
pub(crate) use allocator::select_size_classes;
pub use compile::{at_native_compilation, at_phase_end};
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub use image::map_touched_pages_only;
pub use phase::{COMPILED_ENTRY_SYMBOL, quench_pages_registered};
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub use startup::fault_only_touched_pages;
pub use startup::{default_collection_boundary, select_memory_policy, select_memory_policy_for};
#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
pub fn map_touched_pages_only() {}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
use crate::host::image::{self, page_size};
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
use pacing::{record_release, release_due, released_within_pace};
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
use pressure::{NEW_HIGH, file_pages_weigh};

/// Unmaps clean image pages from the resident set; the next touch of each refaults it
/// from its file. At every boundary, so the resident code is what the run touched since the
/// last release, its working set, not every page it ever touched (V8-v7 richards, x86_64,
/// median of 3, 2026-11-27: max RSS no-JIT 7.2 -> 6.0 MB, default 16.4 -> 12.6 MB; minor faults
/// +10-80% across V8-v7, CPU time within 1% but splay default +4%).
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub fn release_read_only_pages() {
    release_full::<true>();
}

/// The release at the process's start, before anything but the loader's pages is resident: the
/// file pages are the whole resident set, so it is not weighed (`file_pages_weigh` read the
/// resident counts twice for a known answer).
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub fn release_read_only_pages_at_start() {
    if image::registration_active() {
        release_full::<false>();
    } else {
        // Keep the executable through startup, including its RELRO pages.
        // The first full release will classify those pages.
        record_release();
        image::release_loader_code();
    }
}

/// Releases the read-only pages; `WEIGH` skips the release when the file pages are a small
/// share of the resident set (`file_pages_weigh`), which a paced release does not need: at
/// its pace the refaults stay bounded however large the heap.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn release_full<const WEIGH: bool>() {
    record_release();
    NEW_HIGH.released_now();
    if WEIGH && !file_pages_weigh() {
        return;
    }
    image::release_all();
}

/// A collection boundary's release (`at_collection_boundary`). Both policies pace read-only
/// page releases (`release_when_due`); memory-first additionally trims free system-allocator
/// pages whenever that paced release fires.
/// Releasing at every collection cost Babylon 12% of its score (JetStream 3,
/// x86_64, 2026-11-07), and unpaced `MemoryFirst` collection releases wiped active ELF
/// `.text`/`.rodata` + `malloc_trim(0)` on every full GC (~6,510 `madvise` calls in 0.5 s on
/// AWFY Lua `sieve`, slowing it 2.3x).
pub fn release_at_collection(returns_pages: bool) {
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    let released = release_when_due();
    #[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
    let released = true;
    if returns_pages && released {
        release_free_heap_pages();
    }
}

/// Release at a new high when file pages exceed the refault baseline.
/// Hosts opting into periodic releases still sample every collection so
/// the next comparison includes the peak just before a periodic release.
/// Returns `true` when pages were released.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn release_when_due() -> bool {
    let pace_elapsed = !released_within_pace();
    if let Some(file) = NEW_HIGH.collection_due(pace_elapsed) {
        image::split_cold_rodata();
        release_full::<false>();
        NEW_HIGH.record_collection_release(file);
        return true;
    }
    false
}

/// Returns the allocator's free pages to the system: a compilation frees its syntax tree
/// and passes, whose pages would otherwise stay resident beside the program.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
pub fn release_free_heap_pages() {
    // SAFETY: `malloc_trim` only advises the kernel about free allocator memory.
    unsafe {
        libc::malloc_trim(0);
    }
}

#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
pub fn release_free_heap_pages() {}

#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
pub fn release_read_only_pages() {}
