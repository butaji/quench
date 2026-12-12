//! Start-up memory policy for every quench executable: the CLI and each native image expand
//! [`install_process_start!`](crate::install_process_start) and call [`begin_main`] first, so a
//! compiled program keeps resident only what it touches, as the CLI does.

/// glibc serves allocations of this size and larger with their own mappings, and would raise
/// the threshold each time such a mapping is freed, after which large allocations stay in the
/// heap and remain resident once freed. Pinning it keeps a freed large allocation (a module's
/// source, a compiler arena) returned to the system; at glibc's initial 128 KiB each mapped
/// allocation refaulted all its pages (no-JIT x86_64, 2026-11-08, minor faults 128 KiB -> 1 MiB:
/// web-ssr 36K -> 30K, first-inspector-code-load 24K -> 18K, Sunspider 50K -> 37K, typescript-lib
/// 122K -> 119K; max RSS +0-2 MB, pdfjs 39 -> 29 MB). 4 MiB peaked 3-4 MB higher on mandreel.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
const MMAP_THRESHOLD_BYTES: libc::c_int = 1 << 20;

/// The glibc tunable that, when set, already fixes the threshold.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
const MMAP_THRESHOLD_VARIABLE: &str = "MALLOC_MMAP_THRESHOLD_";

/// Runs from `.init_array`, before the Rust runtime and `main`: from here on a fault on the
/// read-only file mappings maps only the touched page, and the pages the C runtime's start
/// faulted in with their neighbours are released.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub extern "C" fn fault_only_touched_pages() {
    super::resident_pages::map_touched_pages_only();
    super::resident_pages::release_read_only_pages_at_start();
    quench_runtime::set_compile_phase_boundary(super::resident_pages::at_compile_phase);
    quench_runtime::set_record_read(super::resident_pages::release_read_record);
}

/// The start of `main`: the CLI's signal dispositions and the allocator's
/// mapping threshold.
pub fn begin_main() -> Result<(), String> {
    #[cfg(unix)]
    open_standard_streams();
    #[cfg(target_os = "linux")]
    crate::shared_run::initialize_cli_process_signals()
        .map_err(|error| format!("initialize CLI process signals: {error}"))?;
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    if std::env::var_os(MMAP_THRESHOLD_VARIABLE).is_none() {
        // SAFETY: mallopt only adjusts allocator parameters; no allocation is in flight.
        unsafe { libc::mallopt(libc::M_MMAP_THRESHOLD, MMAP_THRESHOLD_BYTES) };
    }
    Ok(())
}

/// The start code a run maps at once (`start_text::populate`), by the frontend it chose and the
/// tiers it runs: the effect of that choice.
#[derive(Clone, Copy)]
pub enum StartSpan {
    /// Every function a JavaScript start executes, the JIT's included.
    JavaScript,
    /// The functions a JavaScript start executes under `--no-jit`.
    JavaScriptInterpreter,
    /// The functions a Lua start executes under `--no-jit`.
    Lua,
}

/// Maps the code of the start `start` in one call.
pub fn map_start(start: StartSpan) {
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    super::start_text::populate(start);
    #[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
    let _ = start;
}

/// The standard descriptors.
#[cfg(unix)]
const STANDARD_STREAMS: libc::c_int = 3;

/// Opens `/dev/null` on each standard descriptor the process started without, as the Rust
/// runtime's start would (an entry that bypasses it calls this): a file opened later must not
/// take descriptor 1 and receive what the program prints.
#[cfg(unix)]
fn open_standard_streams() {
    let mut streams: [libc::pollfd; STANDARD_STREAMS as usize] =
        std::array::from_fn(|fd| libc::pollfd {
            fd: fd as libc::c_int,
            events: 0,
            revents: 0,
        });
    // SAFETY: polls the three descriptors with no timeout; `streams` outlives the call.
    if unsafe { libc::poll(streams.as_mut_ptr(), streams.len() as libc::nfds_t, 0) } < 0 {
        return;
    }
    for _ in streams
        .iter()
        .filter(|stream| stream.revents & libc::POLLNVAL != 0)
    {
        // SAFETY: opens a path; the lowest free descriptor is the closed standard one.
        unsafe { libc::open(c"/dev/null".as_ptr(), libc::O_RDWR) };
    }
}

/// Installs [`fault_only_touched_pages`] in the expanding executable's `.init_array`. A library
/// cannot: its hook would run in every binary that links it, test runners included.
#[macro_export]
macro_rules! install_process_start {
    () => {
        #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
        #[used]
        #[unsafe(link_section = ".init_array")]
        static FAULT_ONLY_TOUCHED_PAGES: extern "C" fn() =
            $crate::host::process_start::fault_only_touched_pages;
    };
}
