//! Read-only file pages are clean: bootstrap and compilation fault in code and constant data
//! that a script's run never touches again. Releasing them from the process after compilation
//! keeps only what the run touches resident; a released page that is used again refaults from
//! the page cache. Two kinds of segment qualify: the executable's read-only segments (headers,
//! `.rodata`, `.eh_frame` and `.text`, linked at a fixed address with nothing relocated in
//! them) and every library's code segment. A library's read-only data does not: its RELRO
//! pages hold relocations the loader wrote.
//!
//! Faults on these mappings map only the touched page (`map_touched_pages_only`), so what stays
//! resident is what bootstrap, compilation and the run touch, without their cached neighbours.

mod compile;
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
mod darwin;
mod pacing;
mod phase;
mod residency;
mod segments;
mod touched;

pub use compile::{at_native_compilation, at_phase_end, NativeCompilation};
pub use phase::COMPILED_ENTRY_SYMBOL;
pub use touched::map_touched_pages_only;

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
use pacing::{record_release, release_due, released_within_pace};
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
use residency::{file_pages_weigh, NEW_HIGH};
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
use segments::{loaded_segments, unwritten_relro_pages, ReleasedSegment};

/// Unmaps the read-only pages above from the resident set; the next touch of each refaults it
/// from its file. At every boundary, so the resident code is what the run touched since the
/// last release, its working set, not every page it ever touched (V8-v7 richards, x86_64,
/// median of 3, 2026-11-27: max RSS no-JIT 7.2 -> 6.0 MB, default 16.4 -> 12.6 MB; minor faults
/// +10-80% across V8-v7, CPU time within 1% but splay default +4%).
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub fn release_read_only_pages() {
    release_read_only_pages_weighed(true);
}

/// The release at the process's start, before anything but the loader's pages is resident: the
/// file pages are the whole resident set, so it is not weighed (`file_pages_weigh` read the
/// resident counts twice for a known answer).
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub fn release_read_only_pages_at_start() {
    if touched::registration().is_some() {
        release_read_only_pages_weighed(false);
    } else {
        // With fault-around the first access repopulates neighbouring RELRO
        // pages. Defer their page map scan until the first full release.
        record_release();
        segments::release_segments(ReleasedSegment::Clean);
    }
}

/// Releases the read-only pages; `weighed` skips the release when the file pages are a small
/// share of the resident set (`file_pages_weigh`), which a paced release does not need: at
/// its pace the refaults stay bounded however large the heap.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn release_read_only_pages_weighed(weighed: bool) {
    record_release();
    NEW_HIGH.released_now();
    if weighed && !file_pages_weigh() {
        return;
    }
    let segments = loaded_segments(ReleasedSegment::Clean);
    for &(start, end) in segments.iter().chain(unwritten_relro_pages()) {
        discard_file_pages(start, end - start);
    }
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
    let released = release_when_due::<true>();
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
pub(super) fn release_when_due<const PERIODIC: bool>() -> bool {
    if NEW_HIGH.release_due() {
        release_read_only_pages_weighed(false);
        NEW_HIGH.collection_released_now();
        return true;
    }
    if PERIODIC && !released_within_pace() && NEW_HIGH.periodic_due() {
        release_read_only_pages_weighed(false);
        NEW_HIGH.collection_released_now();
        return true;
    }
    false
}

/// Discards the pages of `start..start + length`: a private file mapping that is never written,
/// so the next touch reads the file's contents back.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub(super) fn discard_file_pages(start: usize, length: usize) {
    // SAFETY: the range is a private file mapping that is never written; discarding its pages
    // loses nothing.
    unsafe {
        libc::madvise(start as *mut libc::c_void, length, libc::MADV_DONTNEED);
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub(super) fn page_size() -> usize {
    // SAFETY: `sysconf` reads a constant of the system.
    unsafe { libc::sysconf(libc::_SC_PAGESIZE) as usize }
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

