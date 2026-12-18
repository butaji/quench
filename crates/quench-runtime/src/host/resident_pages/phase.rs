//! The run phases a process passes and the text regions whose residency ends with each.
//!
//! A process prepares its first program, builds its realm and starts its host.
//! A host can then compile another entry before running it. The link order
//! (`tools/link-order.sh`, `phase-order`) places each function by the last phase that executes it:
//!
//! ```text
//! run | quench_run_text_end | compile | quench_compile_text_end | boot | quench_boot_text_end | realm | rest
//! ```
//!
//! The marker and release boundary come from the same row. The link order
//! controls how much of the prefix is actually reused by the next phase.

use crate::host::PhaseEnd;

/// Emit the profiling marker and return the last text boundary to retain.
pub(super) fn finish(end: PhaseEnd) -> extern "C" fn() -> u32 {
    match end {
        // The first program has already been lowered. Keep the run prefix
        // and the boot and realm suffix on either side of the compiler.
        PhaseEnd::ProgramPrepared => {
            quench_program_prepared();
            quench_run_text_end
        }
        PhaseEnd::RealmBuilt => {
            quench_realm_built();
            quench_boot_text_end
        }
        PhaseEnd::Boot => {
            quench_boot_done();
            quench_compile_text_end
        }
        PhaseEnd::EntryCompiled => {
            quench_entry_compiled();
            quench_run_text_end
        }
    }
}

/// Marks the end of the process start: the read-only mappings fault only touched pages from
/// here on. The link order places the code that runs before it in one fault-around window.
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "C" fn quench_pages_registered() {
    std::hint::black_box(());
}

/// Marks the point after the first program has been prepared. It does nothing: profiling splits
/// there.
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "C" fn quench_program_prepared() {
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

#[cfg(test)]
#[test]
fn phases_retain_their_live_text_prefix() {
    assert_eq!(finish(PhaseEnd::ProgramPrepared)(), RUN_TEXT_END_MARK);
    assert_eq!(finish(PhaseEnd::RealmBuilt)(), BOOT_TEXT_END_MARK);
    assert_eq!(finish(PhaseEnd::Boot)(), COMPILE_TEXT_END_MARK);
    assert_eq!(finish(PhaseEnd::EntryCompiled)(), RUN_TEXT_END_MARK);
}
