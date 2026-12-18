//! The read-only pages' releases at the run's phase ends (`phase`) and at native compilations.

use super::phase;
use super::*;
use crate::host::PhaseEnd;

/// The process's action at one of the entry's phase ends (`crate::host::phase_end`):
/// retire the text of the completed work. The first compilation can
/// precede boot, so its lifetime ends inside the image, not at its end.
pub fn at_phase_end(end: PhaseEnd) {
    let _boundary = phase::finish(end);
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        record_release();
        match end {
            PhaseEnd::ProgramPrepared => {
                image::release_compiler_image(_boundary, phase::quench_compile_text_end);
            }
            PhaseEnd::RealmBuilt | PhaseEnd::Boot => image::release_bootstrap_text(_boundary),
            PhaseEnd::EntryCompiled => {
                image::release_after(_boundary);
                image::arm_at_entry_compiled(phase::quench_run_text_end as *const () as usize);
            }
        }
    }
    if end == PhaseEnd::EntryCompiled {
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        darwin::release_main_text();
        release_free_heap_pages();
    }
}

/// The native compilations started before splitting cold `.rodata` or releasing unpaced before
/// compilation: skips the first tiny JIT compilation (e.g. `hi.wasm default`).
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const RODATA_SPLIT_MIN_COMPILATIONS: u32 = 2;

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
        NativeCompilation::Before => {
            let count = STARTED.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
            if count >= RODATA_SPLIT_MIN_COMPILATIONS {
                image::split_cold_rodata();
            }
            count
        }
        NativeCompilation::After => STARTED.load(std::sync::atomic::Ordering::Relaxed),
    };
    let skip_first_before =
        matches!(boundary, NativeCompilation::Before) && started < RODATA_SPLIT_MIN_COMPILATIONS;
    let returns_pages = startup::process_memory_policy()
        .is_some_and(crate::MemoryPolicy::returns_pages_at_collections);
    let release = !skip_first_before
        && (returns_pages || started <= UNPACED_NATIVE_COMPILATIONS || release_due());
    if release {
        release_full::<false>();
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
