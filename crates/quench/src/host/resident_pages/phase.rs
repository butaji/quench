//! Run phases and their diagnostics: the RSS report at each phase boundary
//! (`QUENCH_TRACE=rss-phases`), the profiling symbol at entry compilation, and the note of the
//! first collection.

/// Marks the point where the entry has compiled and its run begins. It does nothing: profiling
/// splits there (`valgrind --tool=callgrind --dump-before=quench_entry_compiled`), so the trained
/// link order can lay the functions a run executes together, ahead of start-up code.
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "C" fn quench_entry_compiled() {
    std::hint::black_box(());
    phase_peak("entry compiled");
}

/// Preserve the profiling boundary in the native image's exported interface.
pub(crate) const COMPILED_ENTRY_SYMBOL: &str = stringify!(quench_entry_compiled);

/// The kernel's per-process status, for `phase_peak`.
#[cfg(target_os = "linux")]
const STATUS_PATH: &str = "/proc/self/status";

/// Writing this to `CLEAR_REFS_PATH` resets the process's peak resident set (`VmHWM`).
#[cfg(target_os = "linux")]
const RESET_PEAK: &str = "5";
#[cfg(target_os = "linux")]
const CLEAR_REFS_PATH: &str = "/proc/self/clear_refs";

/// Diagnostic (`QUENCH_TRACE=rss-phases`): reports on stderr the peak resident set since the previous
/// boundary, the resident anonymous and file pages now, and the minor faults and time since the
/// first boundary, then resets the peak, so that
/// each phase of a run (load, start-up, entry compilation, the run up to its first
/// collection, the rest) reports its own peak.
#[cfg(target_os = "linux")]
pub fn phase_peak(phase: &str) {
    if !quench_runtime::trace::Channel::RssPhases.on() {
        return;
    }
    let status = std::fs::read_to_string(STATUS_PATH).unwrap_or_default();
    let field = |name: &str| {
        status
            .lines()
            .find_map(|line| line.strip_prefix(name))
            .map_or("?", str::trim)
            .to_owned()
    };
    /// When the first phase was reported: each later one reports its time since.
    static FIRST: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    let since = FIRST.get_or_init(std::time::Instant::now).elapsed();
    // SAFETY: `getrusage` writes only the struct passed.
    let faults = unsafe {
        let mut usage = std::mem::zeroed::<libc::rusage>();
        libc::getrusage(libc::RUSAGE_SELF, &mut usage);
        usage.ru_minflt
    };
    eprintln!(
        "quench: rss phase {phase:<20} peak {:>10} anon {:>10} file {:>10} minor faults {faults:>6} at {:>8} us",
        field("VmHWM:"),
        field("RssAnon:"),
        field("RssFile:"),
        since.as_micros()
    );
    let _ = std::fs::write(CLEAR_REFS_PATH, RESET_PEAK);
}

/// macOS exposes current resident bytes and cumulative fault counts. These are
/// boundary samples, not Linux's resettable per-phase peak or anonymous/file split.
#[cfg(target_os = "macos")]
pub fn phase_peak(phase: &str) {
    if !quench_runtime::trace::Channel::RssPhases.on() {
        return;
    }
    let mut info = std::mem::MaybeUninit::<libc::proc_taskinfo>::uninit();
    let bytes = std::mem::size_of::<libc::proc_taskinfo>() as libc::c_int;
    // SAFETY: the kernel writes at most `bytes` to the correctly sized output.
    let written = unsafe {
        libc::proc_pidinfo(
            libc::getpid(),
            libc::PROC_PIDTASKINFO,
            0,
            info.as_mut_ptr().cast(),
            bytes,
        )
    };
    if written != bytes {
        eprintln!("quench: rss phase {phase:<20} unavailable");
        return;
    }
    // SAFETY: the API returned the complete initialized structure.
    let info = unsafe { info.assume_init() };
    eprintln!(
        "quench: rss phase {phase:<20} resident_bytes {} cumulative_faults {} cumulative_pageins {}",
        info.pti_resident_size, info.pti_faults, info.pti_pageins
    );
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub fn phase_peak(_phase: &str) {}

/// Notes a collection boundary: the run's first marks the start-up phase's peak.
///
/// Console output no longer releases the read-only pages around itself: the release before
/// and after each output refaulted the run's own code at its next iteration, where output
/// falls once per iteration (JetStream 3 no-JIT, x86_64, 3 alternating runs, 2026-11-15:
/// octane-code-load 1,682 minor faults per extra iteration, prismjs-startup +31.6% and
/// octane-code-load +21.6% score without it, max RSS within 1 MB, inspector code-load 2 MB lower).
pub fn note_collection() {
    static FIRST: std::sync::Once = std::sync::Once::new();
    FIRST.call_once(|| phase_peak("run to collection"));
}
