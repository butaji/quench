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
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod tracked;

pub(crate) use compile::compile_module;
pub use compile::{
    at_compile_phase, at_native_compilation, release_after_entry_compile,
    release_before_entry_compile, release_main_text_at_phase_boundary,
    NativeCompilation,
};
pub use pacing::{hold_read_only_pages, ADOPTED_HOLD_WORK};
pub(crate) use phase::COMPILED_ENTRY_SYMBOL;
pub use phase::quench_entry_compiled;
pub use touched::map_touched_pages_only;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub use tracked::{
    map_read_only_file, release_read_record, release_tracked_bytes, unmap_tracked_mapping,
};

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
use pacing::{held, record_release, released_within, released_within_pace, LOAD_RELEASE_INTERVAL};
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
use residency::{file_pages_weigh, NEW_HIGH};
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
use segments::{loaded_segments, unwritten_relro_pages, ReleasedSegment};
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
use tracked::{Arena, TRACKED_MAPPINGS};

/// Releases the read-only pages after a library load unless they were released less than
/// `LOAD_RELEASE_INTERVAL` ago.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub fn release_read_only_pages_after_load() {
    if !released_within(LOAD_RELEASE_INTERVAL) {
        release_read_only_pages();
    }
}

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

/// Releases the read-only pages at a run's one-off boundary (around output after a
/// collection, before teardown) whatever share of the resident set they are
/// (`file_pages_weigh`): such a boundary comes at most once per collection, so its refaults
/// stay bounded, and it falls at the heap's high, where JetStream 3's end-of-run summary
/// otherwise faulted its code in beside the run's (no-JIT, x86_64, 5 runs, 2026-11-15, max RSS
/// MB: OfflineAssembler 18.3 -> 17.4, sync-fs 18.7 -> 17.9, gbemu 19.4 -> 18.5, Air 17.9 ->
/// 17.4, pdfjs 24.0 -> 23.5; scores within noise). Weighed, the release was skipped once the
/// heap passed three times the code.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub fn release_read_only_pages_at_boundary() {
    release_read_only_pages_weighed(false);
}

/// Releases the read-only pages; `weighed` skips the release when the file pages are a small
/// share of the resident set (`file_pages_weigh`), which a paced release does not need: at
/// its pace the refaults stay bounded however large the heap.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn release_read_only_pages_weighed(weighed: bool) {
    if held() {
        return;
    }
    record_release();
    NEW_HIGH.released_now();
    if weighed && !file_pages_weigh() {
        return;
    }
    let segments = loaded_segments(ReleasedSegment::Clean);
    for &(start, end) in segments.iter().chain(unwritten_relro_pages()) {
        discard_file_pages(start, end - start);
    }
    release_tracked_mappings();
}

/// A collection boundary's release (`at_collection_boundary`). Memory-first returns the
/// read-only pages and the system allocator's free pages at every boundary.
/// Throughput mode releases clean pages at new highs or on the work clock.
/// Releasing at every collection cost Babylon 12% of its score (JetStream 3,
/// x86_64, 2026-11-07). A `malloc_trim` advises every free run of every arena with its own `madvise`, each a TLB
/// shootdown that interrupts the thread beside the code generator: with the paced trim removed,
/// earley-boyer's CPU time fell 8% with no peak-RSS change on earley-boyer, raytrace or splay
/// (V8-v7, JIT, x86_64, 2026-11-12; ~5,700 of its ~7,500 `madvise` calls).
pub fn release_at_collection(returns_pages: bool) {
    if returns_pages {
        #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
        release_read_only_pages();
        release_free_heap_pages();
        return;
    }
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    release_when_due::<true>();
}

/// Release at a new high when file pages exceed the refault baseline.
/// Hosts opting into periodic releases still sample every collection so
/// the next comparison includes the peak just before a periodic release.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub(super) fn release_when_due<const PERIODIC: bool>() {
    if NEW_HIGH.release_due() || (PERIODIC && !released_within_pace()) {
        release_read_only_pages_weighed(false);
    }
}

/// Discards the pages of `start..start + length`: a private file mapping that is never written,
/// or the arena's reserved pages, so the next touch reads the file's contents back.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub(super) fn discard_file_pages(start: usize, length: usize) {
    // SAFETY: the range is a private file mapping that is never written, or reserved pages
    // nothing uses; discarding them loses nothing.
    unsafe {
        libc::madvise(start as *mut libc::c_void, length, libc::MADV_DONTNEED);
    }
}

/// Discards the pages of every tracked mapping, and the deferred ranges with them. Held while
/// releasing, so no tracked mapping is unmapped meanwhile.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn release_tracked_mappings() {
    if let Ok(mut mappings) = TRACKED_MAPPINGS.lock() {
        mappings.pending.clear();
        mappings.pending_bytes = 0;
        let spans = mappings.arena.as_ref().map(Arena::used).into_iter();
        for (start, length) in spans.chain(mappings.outside.iter().copied()) {
            discard_file_pages(start, length);
        }
    }
}

/// Releases the read-only pages and, besides them, the clean pages of the read-only data
/// mappings, for a compilation's phase boundaries: a small program's peak is its entry
/// compilation, when the parser's constants and the code generator's would be resident
/// together (V8-v7 max RSS, bolted static x86_64, 2026-10-20: Crypto 3096 -> 2956 KiB,
/// Richards 2512 -> 2368, RayTrace 2968 -> 2824). Collections do not page data out: a long
/// run refaults its data between them, at its heap's peak (RegExp +60-150 KiB). A data page
/// a relocation or an early write made private stays: `MADV_PAGEOUT` reclaims only what
/// it can drop or swap.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub fn release_read_only_code_and_data() {
    if held() {
        return;
    }
    release_read_only_pages();
    for (start, end) in loaded_segments(ReleasedSegment::LibraryData) {
        // SAFETY: paging out never changes a mapping's contents.
        unsafe {
            libc::madvise(start as *mut libc::c_void, end - start, libc::MADV_PAGEOUT);
        }
    }
}

#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
pub fn release_read_only_code_and_data() {}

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

#[cfg(all(unix, not(all(target_os = "linux", target_arch = "x86_64"))))]
pub fn map_read_only_file(fd: libc::c_int, length: usize) -> Option<usize> {
    // SAFETY: a fresh read-only private mapping of an open file.
    let address = unsafe {
        libc::mmap(
            std::ptr::null_mut(),
            length,
            libc::PROT_READ,
            libc::MAP_PRIVATE,
            fd,
            0,
        )
    };
    (address != libc::MAP_FAILED).then_some(address as usize)
}

#[cfg(all(unix, not(all(target_os = "linux", target_arch = "x86_64"))))]
pub fn unmap_tracked_mapping(start: usize, length: usize) {
    // SAFETY: the caller owns the mapping.
    unsafe {
        libc::munmap(start as *mut libc::c_void, length);
    }
}

#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
pub fn release_read_only_pages() {}

/// Releases the read-only pages at a run's one-off boundary; nothing to release here.
#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
pub fn release_read_only_pages_at_boundary() {}

#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
pub fn release_tracked_bytes(_bytes: &[u8]) {}

#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
pub fn release_read_record(_bytes: &[u8]) {}

#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
pub fn release_read_only_pages_after_load() {}
