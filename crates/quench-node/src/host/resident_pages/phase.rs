//! The run phases a process passes and the text regions whose residency ends with each.
//!
//! A process builds its realm, starts its host, compiles its entry, then runs. The link order
//! (`tools/link-order.sh`, `phase-order`) places each function by the last phase that executes it:
//!
//! ```text
//! run | quench_run_text_end | compile | quench_compile_text_end | boot | quench_boot_text_end | realm | rest
//! ```
//!
//! so a phase's end releases exactly the text after its marker: code no later phase executes.
//! Nothing a later phase runs leaves, so nothing refaults. The marker calls double as the
//! profiling boundaries the training splits at (`--dump-before`).

use quench_runtime::host::PhaseEnd;

/// The first address of the text whose residency ends at `end`.
pub(super) fn released_from(end: PhaseEnd) -> extern "C" fn() -> u32 {
    match end {
        PhaseEnd::RealmBuilt => quench_boot_text_end,
        PhaseEnd::Boot => quench_compile_text_end,
        PhaseEnd::EntryCompiled => quench_run_text_end,
    }
}

/// Calls the profiling marker of `end`.
pub(super) fn mark(end: PhaseEnd) {
    match end {
        PhaseEnd::RealmBuilt => quench_realm_built(),
        PhaseEnd::Boot => quench_boot_done(),
        PhaseEnd::EntryCompiled => quench_entry_compiled(),
    }
}

/// Marks the end of the process start: the read-only mappings fault only touched pages from
/// here on. The link order places the code that runs before it in one fault-around window.
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "C" fn quench_pages_registered() {
    std::hint::black_box(());
}

/// Marks the end of the realm's build. It does nothing: profiling splits there.
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "C" fn quench_realm_built() {
    std::hint::black_box(());
}

/// Marks the end of boot. It does nothing: profiling splits there.
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "C" fn quench_boot_done() {
    std::hint::black_box(());
}

/// Marks the point where the entry has compiled and its run begins. It does nothing: profiling
/// splits there (`valgrind --tool=callgrind --dump-before=quench_entry_compiled`).
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "C" fn quench_entry_compiled() {
    std::hint::black_box(());
}

/// The value `quench_run_text_end` returns.
const RUN_TEXT_END_MARK: u32 = 1;
/// The value `quench_compile_text_end` returns.
const COMPILE_TEXT_END_MARK: u32 = 2;
/// The value `quench_boot_text_end` returns.
const BOOT_TEXT_END_MARK: u32 = 3;

/// The function the link order places right after the run region.
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "C" fn quench_run_text_end() -> u32 {
    std::hint::black_box(RUN_TEXT_END_MARK)
}

/// The function the link order places right after the compile region.
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "C" fn quench_compile_text_end() -> u32 {
    std::hint::black_box(COMPILE_TEXT_END_MARK)
}

/// The function the link order places right after the boot region.
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "C" fn quench_boot_text_end() -> u32 {
    std::hint::black_box(BOOT_TEXT_END_MARK)
}

/// Preserve the profiling boundary in the native image's exported interface.
pub const COMPILED_ENTRY_SYMBOL: &str = stringify!(quench_entry_compiled);
