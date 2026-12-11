//! Run phase markers: the profiling symbol at entry compilation.

/// Marks the point where the entry has compiled and its run begins. It does nothing: profiling
/// splits there (`valgrind --tool=callgrind --dump-before=quench_entry_compiled`), so the trained
/// link order can lay the functions a run executes together, ahead of start-up code.
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "C" fn quench_entry_compiled() {
    std::hint::black_box(());
}

/// Preserve the profiling boundary in the native image's exported interface.
pub(crate) const COMPILED_ENTRY_SYMBOL: &str = stringify!(quench_entry_compiled);
