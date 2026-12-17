//! The read-only pages' releases at the run's phase ends (`phase`) and at native compilations.

use super::phase;
use super::*;
use quench_runtime::host::PhaseEnd;

/// The process's action at one of the entry's phase ends (`quench_runtime::host::phase_end`):
/// its profiling marker, then the text no later phase executes and the clean pages of the
/// read-only data, which a later phase refaults where it reads them. Once the entry is
/// compiled, the allocator also returns the pages the compiler's scratch memory freed.
pub fn at_phase_end(end: PhaseEnd) {
    phase::mark(end);
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    release_from(phase::released_from(end));
    if end == PhaseEnd::EntryCompiled {
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        darwin::release_main_text();
        release_free_heap_pages();
    }
}

/// Releases the text from `start` (rounded up to a page) and every other clean segment.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn release_from(start: usize) {
    record_release();
    let page = page_size();
    let start = start.next_multiple_of(page);
    for (from, to) in loaded_segments(ReleasedSegment::Clean) {
        let from = if (from..to).contains(&start) { start } else { from };
        discard_file_pages(from, to - from);
    }
}

/// A native compilation's boundaries (`Host::before_native_compilation` and
/// `Host::after_native_compilation`).
#[derive(Clone, Copy)]
pub enum NativeCompilation {
    /// The program's pages leave before the code generator's join them.
    Before,
    /// The code generator's pages, and the allocator pages its scratch memory freed, leave
    /// before the program runs on.
    After,
}

/// The native compilations whose boundaries release unpaced under a policy that keeps pages
/// resident across collections (throughput). Later ones release at most once per
/// `LOAD_RELEASE_INTERVAL`. Releasing at every boundary made npm `--jit` runs refault their
/// hot code after each compilation (whatwg-url: 7.5K -> 18.8K faults vs no-JIT). Paced after
/// the first two (TOD-180, plain release build, interleaved): whatwg-url 126 -> 102 ms, axios
/// 123 -> 113, semver 121 -> 110, schema-utils 242 -> 222; releasing around the first eight
/// still cost V8-v7 NavierStokes `--jit` 1.6 MB. Memory-first releases at every boundary.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const UNPACED_NATIVE_COMPILATIONS: u32 = 2;

/// The host's action at a native compilation's boundary: the read-only pages leave, paced by
/// the process's memory policy (`UNPACED_NATIVE_COMPILATIONS`), and after it the allocator's
/// free pages always do.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub fn at_native_compilation(boundary: NativeCompilation) {
    /// The native compilations started.
    static STARTED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let started = match boundary {
        NativeCompilation::Before => STARTED.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1,
        NativeCompilation::After => STARTED.load(std::sync::atomic::Ordering::Relaxed),
    };
    let returns_pages = crate::shared_run::process_memory_policy()
        .is_some_and(quench_runtime::MemoryPolicy::returns_pages_at_collections);
    let release = returns_pages || started <= UNPACED_NATIVE_COMPILATIONS || release_due();
    if release {
        release_read_only_pages();
    }
    if matches!(boundary, NativeCompilation::After) {
        release_free_heap_pages();
    }
}

#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
pub fn at_native_compilation(boundary: NativeCompilation) {
    if matches!(boundary, NativeCompilation::After) {
        release_free_heap_pages();
    }
}
