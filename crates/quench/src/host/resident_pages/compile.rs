//! The read-only pages' releases at each compilation's boundaries: compile phases, the entry
//! compilation's sequence, kept programs, and native compilations.

use super::pacing::{CompileRelease, release_once_per_interval};
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
use super::pacing::{end_adopted_hold, release_due};
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
use super::segments::{ReleasedSegment, release_segments};
use super::*;

/// The host's action at a compilation's phase boundaries (`set_compile_phase_boundary`), each
/// at most once per its interval (`LOAD_RELEASE_INTERVAL`). Code generation pages code and data out
/// (`release_read_only_code_and_data`); compilations that follow it quickly (functions a
/// program builds at run time with `new Function`, `eval` or `vm`) run the same parser and
/// code generator, which a release would only refault, and each release reads the whole
/// mapping table (7% of the `@testing-library/dom` npm scenario's instructions). First calls
/// and lane derivations release nothing: a run's code refaulted after each release, and
/// JetStream 3 without those releases faulted about half as often, ran 5-12% less CPU on its
/// startup tests (prismjs-startup-es6 0.43 -> 0.38 s, crypto 0.24 -> 0.21) and peaked at most
/// 1-2 MB higher (Babylon 12.9 -> 14.6 MB), 2026-11-07.
pub fn at_compile_phase(phase: quench_runtime::CompilePhase) {
    match phase {
        // The entry's analysis and code generation release whatever the pace says
        // (`EntryCompile`); other compilations' analyses run on the parser's pages.
        quench_runtime::CompilePhase::Analysis =>
        {
            #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
            if EntryCompile::Analysis.advance() {
                release_read_only_code_and_data();
            }
        }
        quench_runtime::CompilePhase::CodeGeneration => at_code_generation(),
        quench_runtime::CompilePhase::Encoding => {
            release_once_per_interval(CompileRelease::Encoding, release_read_only_code_and_data)
        }
        quench_runtime::CompilePhase::NativeCodeBegin =>
        {
            #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
            if end_adopted_hold() {
                release_segments(ReleasedSegment::ExecutableData);
            }
        }
        quench_runtime::CompilePhase::NativeCodeDone => {
            #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
            release_read_only_pages_at_boundary();
        }
    }
}

/// Code generation's boundary: the entry's code generation releases whatever the pace says, and
/// the other compilations' release at the interval.
fn at_code_generation() {
    // A compile from source ends a mapped runtime's hold (`end_adopted_hold`).
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    end_adopted_hold();
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    if EntryCompile::CodeGeneration.advance() {
        return release_read_only_code_and_data();
    }
    release_once_per_interval(
        CompileRelease::CodeGeneration,
        release_read_only_code_and_data,
    )
}

/// The release before a kept program loads (`Host::kept_compiled_program`), at most once per
/// `LOAD_RELEASE_INTERVAL`. A bootstrap loads its builtin modules from the compile cache
/// with no compilation boundary between them, so the code each module's set-up ran stayed
/// resident beside the next one's: V8-v7 Richards start-up peaked at 4.0 MB, 3.2 MB with
/// these releases and the two before the bootstrap (`execute_shared_on_worker`).
pub fn release_at_module_load() {
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    if release_due() {
        release_read_only_pages();
    }
}

/// The host's action once a compilation offers its program to the compile cache
/// (`Host::keep_compiled_program`): the compilation is over, and the program runs from its
/// kept form, so the parser's, code generator's and encoder's pages leave before its decode
/// and run fault theirs. A cold run compiles its entry (V8-v7 MemoryFirst cold first run,
/// bolted static x86_64, 9 interleaved runs, 2026-10-25: median max RSS Richards 2700 ->
/// 2448 KiB, DeltaBlue 2880 -> 2604, Crypto 3060 -> 2928, RayTrace 2852 -> 2784); a warm
/// run keeps nothing and never reaches it.
pub fn after_program_kept() {
    release_once_per_interval(CompileRelease::Kept, release_read_only_code_and_data);
}

/// Releases before the entry's compilation, the start-up peak, and lets its own code
/// generation boundary release again whatever the release pace says: only the
/// parser's and compiler's pages, not the bootstrap's, need be resident across it, and the
/// parser's not across its code generation. A bootstrap compilation within the interval had
/// held that boundary (V8-v7 max RSS, entry compiled with the bootstrap cached, bolted static
/// x86_64, 2026-10-22: Crypto 3100-3276 -> 2704-3052 KiB, RayTrace 2996 -> 2764, Richards
/// 2812 -> 2484).
pub fn release_before_entry_compile() {
    phase_peak("start-up");
    release_read_only_code_and_data();
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    ENTRY_COMPILE.store(
        EntryCompile::Analysis as u8,
        std::sync::atomic::Ordering::Relaxed,
    );
}

/// The main entry is compiled: the parser's and compiler's pages leave.
pub fn release_after_entry_compile() {
    release_read_only_code_and_data();
    release_main_text_at_phase_boundary();
}

/// Retire the previous phase's resident main-image translations. Code needed by
/// the next phase refaults at the same addresses from the same backing object.
/// Other platforms retain their existing phase-specific release policy.
pub fn release_main_text_at_phase_boundary() {
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    darwin::release_main_text();
}

/// The entry compilation's boundaries still due to release, in order (`ENTRY_COMPILE`). The
/// parser's pages leave before the analysis as the analyser's do before code generation: a
/// cold entry's parse and analysis had run without a release, and their code (870 KB of file
/// pages) stayed resident beside the parse tree and the analysis tables at the run's peak
/// (V8-v7 Crypto, entry not cached, memory-first, 2026-10-29: 1860 KiB of heap beside
/// 916 KiB of file pages, against a warm run's 2724 KiB peak).
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[derive(Clone, Copy)]
#[repr(u8)]
enum EntryCompile {
    /// No entry compilation is under way.
    Done,
    /// The entry's analysis boundary has yet to come.
    Analysis,
    /// The entry's code generation boundary has yet to come.
    CodeGeneration,
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
impl EntryCompile {
    /// Passes the entry compilation's boundary `self`: whether it was still due. Code
    /// generation is due from either open state, so a compilation without an analysis
    /// boundary still releases there.
    fn advance(self) -> bool {
        let (due, next): (&[Self], Self) = match self {
            Self::Analysis => (&[Self::Analysis], Self::CodeGeneration),
            Self::CodeGeneration => (&[Self::Analysis, Self::CodeGeneration], Self::Done),
            Self::Done => (&[], Self::Done),
        };
        let ordering = std::sync::atomic::Ordering::Relaxed;
        due.iter().any(|&open| {
            ENTRY_COMPILE
                .compare_exchange(open as u8, next as u8, ordering, ordering)
                .is_ok()
        })
    }
}

/// The entry compilation's state (`EntryCompile`), opened before it starts
/// (`release_before_entry_compile`).
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
static ENTRY_COMPILE: std::sync::atomic::AtomicU8 =
    std::sync::atomic::AtomicU8::new(EntryCompile::Done as u8);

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
