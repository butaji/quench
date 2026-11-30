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

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
mod darwin;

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
        status.lines().find_map(|line| line.strip_prefix(name)).map_or("?", str::trim).to_owned()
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
/// boundary samples, not Linux's resettable per-phase peak or anonymous/file split. Each
/// sample also reports the microseconds since the first boundary and the engine's work clock
/// (`clock::now_work`): what a boot's pace boundary has to fall inside of, and what a
/// released boundary freed.
#[cfg(target_os = "macos")]
pub fn phase_peak(phase: &str) {
    if !quench_runtime::trace::Channel::RssPhases.on() {
        return;
    }
    let mut info = std::mem::MaybeUninit::<libc::proc_taskinfo>::uninit();
    let bytes = std::mem::size_of::<libc::proc_taskinfo>() as libc::c_int;
    // SAFETY: the kernel writes at most `bytes` to the correctly sized output.
    let written = unsafe {
        libc::proc_pidinfo(libc::getpid(), libc::PROC_PIDTASKINFO, 0,
            info.as_mut_ptr().cast(), bytes)
    };
    if written != bytes {
        eprintln!("quench: rss phase {phase:<20} unavailable");
        return;
    }
    // SAFETY: the API returned the complete initialized structure.
    let info = unsafe { info.assume_init() };
    static FIRST: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    let us = FIRST.get_or_init(std::time::Instant::now).elapsed().as_micros();
    eprintln!("quench: rss phase {phase:<20} resident_bytes {} cumulative_faults {} cumulative_pageins {} at_us {us} work {}",
        info.pti_resident_size, info.pti_faults, info.pti_pageins, quench_runtime::clock::now_work());
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub fn phase_peak(_phase: &str) {}

/// A release and the refaults of the code a run touches again after it cost about 1.2 ms
/// (about 730 pages at 1.7 µs, the lodash npm scenario, x86_64 VM, 2026-10-19). Releases after
/// library loads (`release_read_only_pages_after_load`) and at compilations' phase boundaries
/// (`at_compile_phase`) each come at most once per this interval,
/// which bounds that cost to about 1% of a run's time: loads that follow each other faster run
/// the same loader and compiler code, which a release would only refault (semver scenario
/// 926 -> 741 ms). Collections release them only under memory-first
/// (`release_at_collection`). Compile phases had released every 5 ms, and inside that when
/// resident code passed 512 KiB, up to a tenth of a run's time: JetStream 3 refaulted its
/// code at nearly every lazy compilation, 2-5x Node's minor faults. At this interval (no-JIT,
/// x86_64, 2026-11-07): minor faults Air 43.6K -> 13.6K, ML 87K -> 16K, octane-code-load
/// 36K -> 15K, Babylon 18K -> 12K; max RSS +0-2 MB (ML 12 -> 14), scores within noise.
/// The interval is engine work (`quench_runtime::clock::now_work`), not wall time, so a run
/// releases at the same points on every run and host.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const LOAD_RELEASE_INTERVAL: u64 = 100_000_000;

/// The engine work (`quench_runtime::clock::now_work`) before which this process releases no
/// read-only pages (`hold_read_only_pages`).
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
static HELD_UNTIL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Keeps every read-only page this process maps until the run has done `work` more engine
/// work (`u64::MAX`: for its life). A process that dumps its runtime (`startup_image::dump`)
/// holds them for its life: finding the segments to release runs the loader's callback
/// (`loaded_segments`), whose frame leaves the loader's addresses in stack slots that a later
/// value copied whole (padding included) carries into the dump. A run that maps its runtime
/// (`startup_image::adopt`) holds them for one release pace (`LOAD_RELEASE_INTERVAL`): the
/// start-up releases drop the bootstrap's code, which such a run never touches, so they would
/// only refault the pages its own start touched (P0 hello, x86_64, best of 60, 2026-11-29:
/// 5.3 -> 4.1 ms, minor faults 2,300 -> 1,256, max RSS 3.4 -> 4.8 MB).
pub fn hold_read_only_pages(work: u64) {
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    HELD_UNTIL.store(quench_runtime::clock::now_work().saturating_add(work), std::sync::atomic::Ordering::Relaxed);
    #[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
    let _ = work;
}

/// Ends a run's finite hold (`hold_read_only_pages`), and reports whether one was in force: a
/// run that maps its runtime holds its start's pages, which its entry's compile from source and
/// its first native compile leave behind (the parser, compiler, lowering and code generator
/// fault their own code in). Held across a cold entry's compile, the compiler's code stayed
/// resident for the run's life (P1 int_loop no-JIT, empty compile cache, x86_64, experiment
/// build, 2026-11-29: max RSS 7.3 -> 4.2 MB, P0 5.6 -> 3.8, P2 7.8 -> 4.9; a warm cache's start
/// decodes, keeps its hold and maps as before). A dumping run's hold, for
/// its life, stays. Released then, the start's read-only data no longer peaks beside the code
/// generator's (P1 int_loop, x86_64, experiment build, 2026-11-29, max RSS min of 20: default
/// 10.2 -> 7.1 MB, u-jit 9.3 -> 7.0, b-jit 7.3 -> 7.1; P2 default 12.2 -> 10.3; wall q25 of 60
/// +1.3 ms, minor faults 2,070 -> 3,830; releasing every read-only segment cost no less, and
/// releasing after the first compile instead lowered the peak 0.8 MB for 4,900 more faults).
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn end_adopted_hold() -> bool {
    use std::sync::atomic::Ordering::Relaxed;
    let until = HELD_UNTIL.load(Relaxed);
    until != u64::MAX && quench_runtime::clock::now_work() < until && HELD_UNTIL.compare_exchange(until, 0, Relaxed, Relaxed).is_ok()
}

/// Discards the pages of `kind`'s segments: clean file pages, which the next touch reads back.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn release_segments(kind: ReleasedSegment) {
    for (start, end) in loaded_segments(kind) {
        // SAFETY: each range is a private file mapping that is never written.
        unsafe {
            libc::madvise(start as *mut libc::c_void, end - start, libc::MADV_DONTNEED);
        }
    }
}

/// Whether the read-only pages stay (`hold_read_only_pages`).
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn held() -> bool {
    quench_runtime::clock::now_work() < HELD_UNTIL.load(std::sync::atomic::Ordering::Relaxed)
}

/// `hold_read_only_pages`'s span for a run that maps its runtime.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub const ADOPTED_HOLD_WORK: u64 = LOAD_RELEASE_INTERVAL;
#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
pub const ADOPTED_HOLD_WORK: u64 = 0;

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
    release_read_only_pages_weighed(false);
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
    LAST_RELEASE_WORK.store(quench_runtime::clock::now_work(), std::sync::atomic::Ordering::Relaxed);
    RELEASED_ONCE.store(true, std::sync::atomic::Ordering::Relaxed);
    NEW_HIGH.collections_since_release.store(0, std::sync::atomic::Ordering::Relaxed);
    if weighed && !file_pages_weigh() {
        return;
    }
    let segments = loaded_segments(ReleasedSegment::Clean);
    for &(start, end) in segments.iter().chain(unwritten_relro_pages()) {
        // SAFETY: each range is a private file mapping that is never written, so discarding
        // its pages loses nothing.
        unsafe {
            libc::madvise(start as *mut libc::c_void, end - start, libc::MADV_DONTNEED);
        }
    }
    // Held while releasing, so no tracked mapping is unmapped meanwhile.
    if let Ok(mut mappings) = TRACKED_MAPPINGS.lock() {
        // Every tracked mapping is released below, deferred ranges with it.
        mappings.pending.clear();
        mappings.pending_bytes = 0;
        let spans = mappings.arena.as_ref().map(Arena::used).into_iter();
        for (start, length) in spans.chain(mappings.outside.iter().copied()) {
            // SAFETY: a tracked mapping is a live, read-only private file mapping, and the
            // arena's used span holds only such mappings and reserved, inaccessible pages.
            unsafe {
                libc::madvise(start as *mut libc::c_void, length, libc::MADV_DONTNEED);
            }
        }
    }
}

/// A collection boundary's release (`at_collection_boundary`). Memory-first returns the
/// read-only pages and the system allocator's free pages at every boundary. The default
/// releases nothing: it keeps the code a run executes again right after (releasing it lowered no
/// JetStream 3 peak RSS, 8 tests, x86_64, 2026-11-07, and cost Babylon 12% of its score), and a
/// `malloc_trim` advises every free run of every arena with its own `madvise`, each a TLB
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
    if NEW_HIGH.release_due() | !released_within_pace() {
        release_read_only_pages_weighed(false);
    }
}

/// A collection boundary's release at a new high of the resident set. Resident code pages
/// count toward a run's peak only while the resident set is at its high: below it they cost
/// nothing, and at it the code touched since the last release (start-up's, the first calls',
/// the harness's) adds to the heap's high. So a collection that finds the resident set at a
/// new high releases the code when its file pages exceed what the run refaulted after the
/// last release (read at the second collection after it) by `NEW_HIGH_FILE_MARGIN_BYTES`: a
/// run whose heap stays below its high, or whose code is all working set, releases nothing
/// more. Collections are the run's own work clock, so the release follows allocation, not the
/// work-clock pace (`RUN_CODE_RELEASE_WORK`), which a run that peaks within its first 250 ms
/// of collections never reaches: JetStream 3's small tests peaked with their start-up code
/// resident (no-JIT, x86_64, 5 runs each, 2026-11-15, max RSS MB: Air 20.3 -> 18.3,
/// validatorjs 21.1 -> 18.8, Sunspider 29.0 -> 26.3, bigint-noble 19.3 -> 17.1, proxy-mobx
/// 17.2 -> 15.8, Babylon 16.1 -> 15.1, prismjs 20.4 -> 19.3, tsf 18.0 -> 16.9; V8-v7 regexp
/// 11.9 -> 11.2, navier-stokes 6.2 -> 5.9, other rows within 0.1; scores within noise).
/// Releasing at every second collection instead cost bigint-noble 15% of its score, and at
/// collections 1, 2, 4, 8 ... left prismjs's late peak with its working set resident.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
struct NewHigh {
    /// The largest resident set a collection boundary has seen.
    resident: std::sync::atomic::AtomicUsize,
    /// The file pages the run refaulted after the last release.
    refaulted: std::sync::atomic::AtomicUsize,
    collections_since_release: std::sync::atomic::AtomicUsize,
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
static NEW_HIGH: NewHigh = NewHigh {
    resident: std::sync::atomic::AtomicUsize::new(0),
    refaulted: std::sync::atomic::AtomicUsize::new(0),
    collections_since_release: std::sync::atomic::AtomicUsize::new(0),
};

/// File pages above those refaulted since the last release that make a release at a new high
/// worth its refaults (`NewHigh`). At 1 MiB V8-v7's runs, whose code is 1-2 MB, kept code
/// the paced release had dropped (earley-boyer 9.3 -> 10.2 MB without the pace).
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const NEW_HIGH_FILE_MARGIN_BYTES: usize = 256 << 10;

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
impl NewHigh {
    fn release_due(&self) -> bool {
        use std::sync::atomic::Ordering::Relaxed;
        let (Some(resident), Some(file)) = (resident_statm_bytes(STATM_RESIDENT_FIELD), resident_file_bytes()) else {
            return false;
        };
        // A collection boundary.
        if self.collections_since_release.fetch_add(1, Relaxed) + 1 == 2 {
            self.refaulted.store(file, Relaxed);
        }
        if resident < self.resident.load(Relaxed) {
            return false;
        }
        self.resident.store(resident, Relaxed);
        file >= self.refaulted.load(Relaxed) + NEW_HIGH_FILE_MARGIN_BYTES
    }
}

/// The default policy's pace for releasing the run's code at collection boundaries. Code a run
/// touched once (start-up, compilation, warm-up paths, the first collection's) otherwise stays
/// resident for the whole run beside the code it executes; a release keeps only the working
/// set the next interval refaults, a few hundred pages, so at this pace the refaults cost well
/// under 1% of a run's time (V8-v7 no-JIT max RSS, x86_64, median of 3, 2026-11-14: richards
/// 6.1 -> 5.2 MB, deltablue 6.8 -> 6.1, crypto 7.6 -> 6.4, raytrace 6.8 -> 6.0, earley-boyer
/// 11.8 -> 10.7, regexp 16.3 -> 14.7, navier-stokes 7.3 -> 6.7, splay unchanged; scores within
/// noise). A 250 ms clock thread releasing between collections peaked higher: the refaulted
/// working set came back within the interval.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
///
/// The pace is engine work (`quench_runtime::clock::now_work`, typical-host nanoseconds),
/// not wall time, since the clock charges native calls and lane runs between collections:
/// 100 ms of work against the former 250 ms wall pace, JS3 no-JIT max RSS equal or lower
/// (median of 3: regexp-octane 13.0 -> 12.8, bigint-noble 16.7 -> 16.5, validatorjs 19.9 ->
/// 19.8, gbemu/proxy-mobx/Air equal), V8-v7 equal or lower (crypto 5.8 -> 5.5, splay 44.9 ->
/// 44.6, richards 4.5 -> 4.4), scores within this host's noise.
const RUN_CODE_RELEASE_WORK: u64 = 100_000_000;

/// Read-only file mappings the host made after start-up (compile-cache entries), released with
/// the segments above. They are mapped side by side in one reserved span (`Arena`), which a
/// release discards with one call: a run that maps hundreds of entries otherwise made a call
/// for each at every release (the chalk npm scenario, x86_64 VM, 2026-10-22: 21,900 madvise
/// calls in a 78 ms run).
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
static TRACKED_MAPPINGS: std::sync::Mutex<TrackedMappings> =
    std::sync::Mutex::new(TrackedMappings {
        arena: None,
        inside: Vec::new(),
        outside: Vec::new(),
        pending: Vec::new(),
        pending_bytes: 0,
    });

/// The tracked mappings, as start and length: those in the arena and those mapped elsewhere
/// once it was full or could not be reserved.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
struct TrackedMappings {
    arena: Option<Arena>,
    inside: Vec<(usize, usize)>,
    outside: Vec<(usize, usize)>,
    /// Page ranges of tracked mappings read and not yet released (`release_tracked_bytes`),
    /// as start and end, and their bytes.
    pending: Vec<(usize, usize)>,
    pending_bytes: usize,
}

/// The ranges, and their bytes, `release_tracked_bytes` defers before releasing them all: a
/// release per decoded record was a call per function an npm package's run decodes (about
/// 6,000 for @babel/helper-module-transforms, x86_64 VM, 2026-10-22), while the deferred
/// pages stay resident no longer than this many more.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const PENDING_RELEASE_RANGES: usize = 32;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const PENDING_RELEASE_BYTES: usize = 256 << 10;

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
impl TrackedMappings {
    fn contains(&self, start: usize, end: usize) -> bool {
        self.inside.iter().chain(&self.outside).any(|&(mapping, length)| mapping <= start && end <= mapping + length)
    }

    /// Releases the deferred ranges (`release_tracked_bytes`).
    fn release_pending(&mut self) {
        for &(start, end) in &self.pending {
            // SAFETY: each range lies in a live, read-only private file mapping (unmapping a
            // mapping drops its ranges), whose discarded pages fault back in from the file.
            unsafe {
                libc::madvise(start as *mut libc::c_void, end - start, libc::MADV_DONTNEED);
            }
        }
        self.pending.clear();
        self.pending_bytes = 0;
    }
}

/// Address space reserved inaccessible for the tracked mappings, filled from its start: a
/// mapping replaces reserved pages, and an unmapped one is reserved again, never reused.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
struct Arena {
    start: usize,
    end: usize,
    next: usize,
}

/// The arena's reserved address space. Reserving costs no memory, only addresses; a process
/// that maps more falls back to mapping each entry on its own.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const ARENA_BYTES: usize = 1 << 32;

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
impl Arena {
    fn reserve() -> Option<Self> {
        // SAFETY: a fresh inaccessible anonymous reservation; nothing else uses its addresses.
        let start = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                ARENA_BYTES,
                libc::PROT_NONE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_NORESERVE,
                -1,
                0,
            )
        };
        (start != libc::MAP_FAILED).then(|| Self { start: start as usize, end: start as usize + ARENA_BYTES, next: start as usize })
    }

    /// The span its mappings have taken, as start and length.
    fn used(&self) -> (usize, usize) {
        (self.start, self.next - self.start)
    }

    fn holds(&self, address: usize) -> bool {
        (self.start..self.end).contains(&address)
    }
}

/// Maps `length` bytes of the open file `fd` read-only and private, a tracked mapping: faults
/// map only the touched page, and releases discard its pages. It lies in the arena while it has room, elsewhere otherwise. None when mapping
/// fails.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub fn map_read_only_file(fd: libc::c_int, length: usize) -> Option<usize> {
    let mut mappings = TRACKED_MAPPINGS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if mappings.arena.is_none() {
        mappings.arena = Arena::reserve();
    }
    let span = length.next_multiple_of(page_size());
    let slot = mappings.arena.as_ref().filter(|arena| arena.end - arena.next >= span).map(|arena| arena.next);
    // SAFETY: a read-only private mapping of an open file, either over reserved arena pages
    // nothing else uses or at an address the kernel picks.
    let address = unsafe {
        libc::mmap(
            slot.map_or(std::ptr::null_mut(), |slot| slot as *mut libc::c_void),
            length,
            libc::PROT_READ,
            libc::MAP_PRIVATE | if slot.is_some() { libc::MAP_FIXED } else { 0 },
            fd,
            0,
        )
    };
    if address == libc::MAP_FAILED {
        return None;
    }
    let address = address as usize;
    // A mapping aligned to a huge page maps a whole huge folio of a cached file on one fault
    // (a 5 MB startup snapshot was 4 MB resident after its records were first read).
    // SAFETY: advice on the live mapping just made; it changes only how faults map.
    unsafe {
        libc::madvise(address as *mut libc::c_void, length, libc::MADV_NOHUGEPAGE);
    }
    register_touched_pages_only(address, length);
    match mappings.arena.as_mut().filter(|_| slot.is_some()) {
        Some(arena) => {
            arena.next += span;
            mappings.inside.push((address, length));
        }
        None => mappings.outside.push((address, length)),
    }
    Some(address)
}

/// Releases the whole pages of `bytes` when they lie in a mapping `map_read_only_file`
/// made; other bytes are left alone.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub fn release_tracked_bytes(bytes: &[u8]) {
    let page = page_size();
    release_tracked_range((bytes.as_ptr() as usize).next_multiple_of(page), (bytes.as_ptr() as usize + bytes.len()) / page * page);
}

/// A decoded deferred record's pages (`quench_runtime::set_record_read`), including the pages
/// it shares with its neighbours: records are mostly smaller than a page and decode in
/// call order, so whole pages would rarely clear; a neighbour still to decode refaults its
/// page from the file.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub fn release_read_record(bytes: &[u8]) {
    let page = page_size();
    let start = bytes.as_ptr() as usize / page * page;
    release_tracked_range(start, (bytes.as_ptr() as usize + bytes.len()).next_multiple_of(page));
}

/// Defers releasing the tracked file pages `start..end` (page-aligned) with the others.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn release_tracked_range(start: usize, end: usize) {
    if start >= end {
        return;
    }
    // Held while releasing, so the mapping is not unmapped meanwhile.
    let Ok(mut mappings) = TRACKED_MAPPINGS.lock() else {
        return;
    };
    if !mappings.contains(start, end) {
        return;
    }
    // A read that continues the last deferred range, as a restore's sequential reads do,
    // extends it.
    match mappings.pending.last_mut() {
        Some(last) if last.0 <= end && start <= last.1 => *last = (last.0.min(start), last.1.max(end)),
        _ => mappings.pending.push((start, end)),
    }
    mappings.pending_bytes += end - start;
    if mappings.pending.len() >= PENDING_RELEASE_RANGES || mappings.pending_bytes >= PENDING_RELEASE_BYTES {
        mappings.release_pending();
    }
}

/// Unmaps a mapping `map_read_only_file` made, once no release can reach it.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub fn unmap_tracked_mapping(start: usize, length: usize) {
    let mut mappings = TRACKED_MAPPINGS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    mappings.inside.retain(|&mapping| mapping != (start, length));
    mappings.outside.retain(|&mapping| mapping != (start, length));
    // A deferred range of the mapping must not be released once its addresses are reused.
    mappings.pending.retain(|&(pending, _)| !(start..start + length).contains(&pending));
    let in_arena = mappings.arena.as_ref().is_some_and(|arena| arena.holds(start));
    // SAFETY: the caller owns the mapping, and the held lock keeps releases off it. An arena
    // mapping's pages are reserved again, so the arena's used span stays wholly mapped.
    unsafe {
        if in_arena {
            libc::mmap(
                start as *mut libc::c_void,
                length,
                libc::PROT_NONE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_NORESERVE | libc::MAP_FIXED,
                -1,
                0,
            );
        } else {
            libc::munmap(start as *mut libc::c_void, length);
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
        quench_runtime::CompilePhase::Analysis => {
            #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
            if EntryCompile::Analysis.advance() {
                release_read_only_code_and_data();
            }
        }
        quench_runtime::CompilePhase::CodeGeneration => {
            // A compile from source ends a mapped runtime's hold (`end_adopted_hold`).
            #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
            end_adopted_hold();
            #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
            if EntryCompile::CodeGeneration.advance() {
                return release_read_only_code_and_data();
            }
            release_once_per_interval(CompileRelease::CodeGeneration, release_read_only_code_and_data)
        }
        quench_runtime::CompilePhase::Encoding => {
            release_once_per_interval(CompileRelease::Encoding, release_read_only_code_and_data)
        }
        quench_runtime::CompilePhase::NativeCodeBegin => {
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

/// The compile-phase releases timed apart from each other (`at_compile_phase`).
#[derive(Clone, Copy)]
enum CompileRelease {
    CodeGeneration,
    Encoding,
    Kept,
}

impl CompileRelease {
    #[cfg_attr(not(all(target_os = "linux", target_arch = "x86_64")), allow(dead_code))]
    const COUNT: usize = 3;
}

/// The process's own memory counts in pages, space-separated (proc(5)).
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const STATM_PATH: &str = "/proc/self/statm";

/// Room for `STATM_PATH`'s seven decimal counts and their separators.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const STATM_BYTES: usize = 128;

/// The field of `STATM_PATH` that counts resident file-backed (and shared) pages.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const STATM_RESIDENT_SHARED_FIELD: usize = 2;

/// The field of `STATM_PATH` that counts all resident pages.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const STATM_RESIDENT_FIELD: usize = 1;

/// The bytes of resident file-backed pages (`STATM_PATH`), read through one descriptor kept
/// open: a budget check runs at each paced compile phase.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn resident_file_bytes() -> Option<usize> {
    resident_statm_bytes(STATM_RESIDENT_SHARED_FIELD)
}

/// The bytes of `STATM_PATH`'s page count at `field`.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn resident_statm_bytes(field: usize) -> Option<usize> {
    use std::os::unix::fs::FileExt;
    static STATM: std::sync::OnceLock<Option<std::fs::File>> = std::sync::OnceLock::new();
    let file = STATM.get_or_init(|| std::fs::File::open(STATM_PATH).ok()).as_ref()?;
    let mut text = [0; STATM_BYTES];
    let length = file.read_at(&mut text, 0).ok()?;
    let pages = std::str::from_utf8(&text[..length])
        .ok()?
        .split_ascii_whitespace()
        .nth(field)?
        .parse::<usize>()
        .ok()?;
    pages.checked_mul(page_size())
}

/// Resident file pages below this share (`1 / divisor`) of the resident set are not worth
/// releasing: a release saves at most their bytes and costs the refaults of the code the run
/// touches again. A run whose heap is a few megabytes keeps code at a large share (V8-v7, file
/// pages about 1.3-2 MB of 3-5 MB) and keeps releasing; a run whose heap dwarfs its code
/// (JetStream's tests, 20-160 MB) no longer refaults its working code tens of times per
/// iteration (web-ssr: about 80 releases and 21K refaults per iteration).
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const FILE_PAGES_RELEASE_SHARE_DIVISOR: usize = 4;

/// Whether the resident file pages are a large enough share of the resident set to release
/// (`FILE_PAGES_RELEASE_SHARE_DIVISOR`); `true` when either count cannot be read.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn file_pages_weigh() -> bool {
    match (resident_file_bytes(), resident_statm_bytes(STATM_RESIDENT_FIELD)) {
        (Some(file), Some(resident)) => file * FILE_PAGES_RELEASE_SHARE_DIVISOR >= resident,
        _ => true,
    }
}

/// When each compile-phase release last ran, indexed by `CompileRelease`.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
static LAST_COMPILE_RELEASES: std::sync::Mutex<[Option<u64>; CompileRelease::COUNT]> =
    std::sync::Mutex::new([None; CompileRelease::COUNT]);

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn release_once_per_interval(release: CompileRelease, action: fn()) {
    let Ok(mut releases) = LAST_COMPILE_RELEASES.lock() else {
        return;
    };
    let last = &mut releases[release as usize];
    let now = quench_runtime::clock::now_work();
    if last.is_some_and(|last| now.saturating_sub(last) < LOAD_RELEASE_INTERVAL) {
        return;
    }
    *last = Some(now);
    drop(releases);
    action();
}

#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
fn release_once_per_interval(_: CompileRelease, _: fn()) {}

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
    ENTRY_COMPILE.store(EntryCompile::Analysis as u8, std::sync::atomic::Ordering::Relaxed);
}

/// The main entry is compiled: the parser's and compiler's pages leave, and the allocator's
/// spans the syntax tree and the passes freed go back to the system before the run's own peak.
pub fn release_after_entry_compile() {
    release_read_only_code_and_data();
    release_main_text_at_phase_boundary();
    release_free_heap_pages();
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
        due.iter().any(|&open| ENTRY_COMPILE.compare_exchange(open as u8, next as u8, ordering, ordering).is_ok())
    }
}

/// The entry compilation's state (`EntryCompile`), opened before it starts
/// (`release_before_entry_compile`).
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
static ENTRY_COMPILE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(EntryCompile::Done as u8);

/// The work clock (`quench_runtime::clock::now_work`) at the last release of the read-only pages.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
static LAST_RELEASE_WORK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Whether the read-only pages left, by any release, less than `RUN_CODE_RELEASE_WORK` of
/// engine work ago: the collection pace follows work done, not wall time, so a run releases
/// at the same collections on every host and under callgrind.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn released_within_pace() -> bool {
    let last = LAST_RELEASE_WORK.load(std::sync::atomic::Ordering::Relaxed);
    quench_runtime::clock::now_work().saturating_sub(last) < RUN_CODE_RELEASE_WORK
}

/// Whether the read-only pages left, by any release, less than `interval` of engine work ago.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn released_within(interval: u64) -> bool {
    let last = LAST_RELEASE_WORK.load(std::sync::atomic::Ordering::Relaxed);
    RELEASED_ONCE.load(std::sync::atomic::Ordering::Relaxed) && quench_runtime::clock::now_work().saturating_sub(last) < interval
}

/// Whether the read-only pages have left once.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
static RELEASED_ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether the process's release pace (`LOAD_RELEASE_INTERVAL`) has passed since the
/// read-only pages last left, by any release.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn release_due() -> bool {
    !released_within(LOAD_RELEASE_INTERVAL)
}

/// The loaded segments a release reaches, by the loader's program headers.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[derive(Clone, Copy, PartialEq, Eq)]
enum ReleasedSegment {
    /// Every non-writable segment of the executable, and every library's code segment: clean
    /// file pages a release discards (`release_read_only_pages`).
    Clean,
    /// Every library's non-writable data segment, which `release_read_only_code_and_data`
    /// pages out. A library's RELRO pages lie in its writable segment, and the executable's
    /// read-only data is `Clean`. The read-only file mappings had been found by parsing the
    /// whole mapping table, a line per compile-cache entry: 4.9% of the undici npm scenario's
    /// instructions (x86_64, 2026-10-22).
    LibraryData,
    /// The executable's read-only data segment, which a run that maps its runtime holds until
    /// its first native compile (`end_adopted_hold`).
    ExecutableData,
    /// Every non-writable segment of the executable and every library, and each one's RELRO
    /// range, read-only once the loader has relocated it: the read-only file mappings
    /// `map_touched_pages_only` registers. Read from the mapping table, they had cost every
    /// start the kernel's formatting of it and its parse (0.05 ms of a 2.5 ms start, P0, 2026-11-29).
    Registered,
}

/// The page-aligned address ranges of the segments `kind` names, from the loader's own table,
/// which names the executable with an empty string. The kernel's vDSO, whose name is not a
/// path, is left out. Each segment is released on its own: one range across the executable's segments spans
/// the unmapped page between them, and the kernel then rejects it. Releases run at every
/// collection, and reading `MAPS_PATH` for them made the kernel format, and the host parse,
/// the whole mapping table each time (about 4% of a `require('util')` run).
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn loaded_segments(kind: ReleasedSegment) -> Vec<(usize, usize)> {
    unsafe extern "C" fn visit(
        info: *mut libc::dl_phdr_info,
        _size: libc::size_t,
        found: *mut libc::c_void,
    ) -> libc::c_int {
        // SAFETY: the loader passes a valid record for each object, and `found` is the pair
        // below for the duration of the call.
        let (info, (kind, segments)) =
            unsafe { (&*info, &mut *found.cast::<(ReleasedSegment, Vec<(usize, usize)>)>()) };
        // SAFETY: a non-null name is a NUL-terminated string the loader owns.
        let first = (!info.dlpi_name.is_null()).then(|| unsafe { *info.dlpi_name });
        let executable = first == Some(0);
        let library = first == Some(b'/' as libc::c_char);
        if !(executable || library) || info.dlpi_phdr.is_null() {
            return 0;
        }
        // SAFETY: `dlpi_phdr` points at `dlpi_phnum` program headers.
        let headers = unsafe { std::slice::from_raw_parts(info.dlpi_phdr, info.dlpi_phnum.into()) };
        let page = page_size();
        segments.extend(headers.iter().filter_map(|header| {
            let code = header.p_flags & libc::PF_X != 0;
            let read_only = header.p_type == libc::PT_LOAD && header.p_flags & libc::PF_W == 0;
            let relro = header.p_type == libc::PT_GNU_RELRO;
            let wanted = match kind {
                ReleasedSegment::Clean => read_only && (executable || code),
                ReleasedSegment::LibraryData => read_only && library && !code,
                ReleasedSegment::ExecutableData => read_only && executable && !code,
                ReleasedSegment::Registered => read_only || relro,
            };
            let start = info.dlpi_addr as usize + header.p_vaddr as usize;
            let end = start + header.p_memsz as usize;
            // The loader protects a RELRO range's whole pages only (`_dl_protect_relro`).
            let end = if relro { end - end % page } else { end.next_multiple_of(page) };
            (wanted && end > start - start % page).then_some((start - start % page, end))
        }));
        0
    }
    let mut found = (kind, Vec::new());
    // SAFETY: `visit` only reads the records and pushes onto the pair's segments.
    unsafe {
        libc::dl_iterate_phdr(Some(visit), (&raw mut found).cast());
    }
    found.1
}

/// The page ranges of the executable's RELRO data its loader never wrote. The loader writes
/// relocations into that range and then makes it read-only, so it lies in a writable segment
/// that `ReleasedSegment::Clean` leaves out. A static executable's relocations fill only its
/// `.got.plt` (IFUNC targets), and the rest of the range stays clean file pages, which
/// start-up's reads fault in with their neighbours before `map_touched_pages_only` turns that
/// off: 196 KiB resident for an empty script, 16 KiB of them written (bolted static x86_64,
/// 2026-10-24). The kernel's page map tells written pages, now private, from file pages. Once
/// the range is read-only no page can become private, so the ranges found at the first
/// release hold for the process's life. Only the executable is read: its loader finished
/// before `main`, while a library loading on another thread may not have written its
/// relocations yet.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn unwritten_relro_pages() -> &'static [(usize, usize)] {
    static PAGES: std::sync::OnceLock<Vec<(usize, usize)>> = std::sync::OnceLock::new();
    PAGES.get_or_init(|| executable_relro().map_or_else(Vec::new, |(start, end)| file_page_runs(start, end)))
}

/// The process's own page map: one little-endian entry per virtual page.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const PAGEMAP_PATH: &str = "/proc/self/pagemap";

/// The bytes of a `PAGEMAP_PATH` entry.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const PAGEMAP_ENTRY_BYTES: usize = std::mem::size_of::<u64>();

/// A `PAGEMAP_PATH` entry's bits (Documentation/admin-guide/mm/pagemap.rst): the page is
/// resident, swapped out, or a file page (or shared anonymous).
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const PAGEMAP_PRESENT: u64 = 1 << 63;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const PAGEMAP_SWAPPED: u64 = 1 << 62;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const PAGEMAP_FILE: u64 = 1 << 61;

/// The runs of pages from `start` to `end` (page-aligned) that hold their file's contents:
/// resident file pages and pages never faulted in, not private copies; none when the page map
/// cannot be read.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn file_page_runs(start: usize, end: usize) -> Vec<(usize, usize)> {
    use std::os::unix::fs::FileExt;
    let page = page_size();
    let mut entries = vec![0; (end - start) / page * PAGEMAP_ENTRY_BYTES];
    let offset = (start / page * PAGEMAP_ENTRY_BYTES) as u64;
    let read = std::fs::File::open(PAGEMAP_PATH).and_then(|map| map.read_exact_at(&mut entries, offset));
    if read.is_err() {
        return Vec::new();
    }
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for (index, entry) in entries.as_chunks::<PAGEMAP_ENTRY_BYTES>().0.iter().enumerate() {
        let entry = u64::from_le_bytes(*entry);
        let private = entry & PAGEMAP_SWAPPED != 0
            || entry & (PAGEMAP_PRESENT | PAGEMAP_FILE) == PAGEMAP_PRESENT;
        if private {
            continue;
        }
        let address = start + index * page;
        match runs.last_mut() {
            Some(run) if run.1 == address => run.1 += page,
            _ => runs.push((address, address + page)),
        }
    }
    runs
}

/// The whole pages of the executable's RELRO range (`PT_GNU_RELRO`), whose partial first and
/// last pages it shares with its segment's other data.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn executable_relro() -> Option<(usize, usize)> {
    unsafe extern "C" fn visit(
        info: *mut libc::dl_phdr_info,
        _size: libc::size_t,
        found: *mut libc::c_void,
    ) -> libc::c_int {
        // SAFETY: the loader passes a valid record for each object, and `found` is the option
        // below for the duration of the call.
        let (info, found) = unsafe { (&*info, &mut *found.cast::<Option<(usize, usize)>>()) };
        // SAFETY: a non-null name is a NUL-terminated string the loader owns.
        let executable = !info.dlpi_name.is_null() && unsafe { *info.dlpi_name } == 0;
        if !executable || info.dlpi_phdr.is_null() {
            return 0;
        }
        // SAFETY: `dlpi_phdr` points at `dlpi_phnum` program headers.
        let headers = unsafe { std::slice::from_raw_parts(info.dlpi_phdr, info.dlpi_phnum.into()) };
        let page = page_size();
        *found = headers.iter().find(|header| header.p_type == libc::PT_GNU_RELRO).map(|header| {
            let start = info.dlpi_addr as usize + header.p_vaddr as usize;
            let end = start + header.p_memsz as usize;
            (start.next_multiple_of(page), end - end % page)
        });
        // The executable is the first object; the walk stops at it.
        1
    }
    let mut found = None;
    // SAFETY: `visit` only reads the records and writes the option.
    unsafe {
        libc::dl_iterate_phdr(Some(visit), (&raw mut found).cast());
    }
    found.filter(|(start, end)| start < end)
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub(super) fn page_size() -> usize {
    // SAFETY: `sysconf` reads a constant of the system.
    unsafe { libc::sysconf(libc::_SC_PAGESIZE) as usize }
}

/// Notes a collection boundary: the run's first marks the start-up phase's peak.
///
/// Console output no longer releases the read-only pages around itself: the release before
/// and after each output refaulted the run's own code at its next iteration, where output
/// falls once per iteration (JetStream 3 no-JIT, x86_64, 3 alternating runs, 2026-11-15:
/// octane-code-load 1,682 minor faults per extra iteration, prismjs-startup +31.6% and
/// octane-code-load +21.6% score without it, max RSS within 1 MB, inspector code-load 2 MB lower).
pub fn note_collection() {
    static FIRST: std::sync::Once = std::sync::Once::new();
    FIRST.call_once(|| {
        // The freed syntax tree, the compilation's passes and the run's first retired objects
        // are free spans in the allocator at this boundary, so the zones give them back once
        // (Darwin's pressure relief, Linux's trim). Per-collection trimming was measured at 8%
        // CPU for no peak gain, which is why this is the first collection alone.
        release_free_heap_pages();
        phase_peak("run to collection");
    });
}

// Darwin's malloc zones give their free spans back when asked (`malloc_zone_pressure_relief`),
// the same request `malloc_trim` makes on Linux: every zone advises the kernel about the pages
// it holds free. libc does not declare it.
#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn malloc_zone_pressure_relief(zone: *mut std::ffi::c_void, goal: usize) -> usize;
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

/// `release_free_heap_pages` on Darwin: every zone (`null`) gives back what it holds free.
#[cfg(target_os = "macos")]
pub fn release_free_heap_pages() {
    // SAFETY: the entry point only advises the kernel about free spans of the zones it walks.
    unsafe {
        malloc_zone_pressure_relief(std::ptr::null_mut(), 0);
    }
}

#[cfg(not(any(all(target_os = "linux", target_env = "gnu"), target_os = "macos")))]
pub fn release_free_heap_pages() {}

/// Faults on the read-only file mappings map only the touched page. A read fault on a file
/// mapping otherwise maps its cached neighbours too (fault-around, 64 KB, or whole large
/// folios), so code and constants a run never touches stay resident beside what it does. The
/// kernel skips fault-around in a mapping registered with userfaultfd for write protection;
/// these mappings are never written, and asynchronous write protection
/// (`UFFD_FEATURE_WP_ASYNC`, Linux 6.7) needs no handler, so the registration only changes
/// fault-around. The descriptor stays open for the process's life (closing it unregisters);
/// without the feature the mappings keep fault-around.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub fn map_touched_pages_only() {
    /// The registration is per process; a second one would only open another descriptor.
    static REGISTERED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if REGISTERED.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    const UFFD_API: u64 = 0xaa;
    const UFFD_USER_MODE_ONLY: libc::c_int = 1;
    const UFFD_FEATURE_WP_ASYNC: u64 = 1 << 15;
    /// `_IOWR(UFFDIO, _UFFDIO_API, struct uffdio_api)`.
    const UFFDIO_API: libc::c_ulong = 0xc018_aa3f;
    #[repr(C)]
    struct UffdioApi {
        api: u64,
        features: u64,
        ioctls: u64,
    }
    // SAFETY: the descriptor is fresh; both ioctls read and write only the structs passed.
    unsafe {
        let fd = libc::syscall(
            libc::SYS_userfaultfd,
            libc::O_CLOEXEC | libc::O_NONBLOCK | UFFD_USER_MODE_ONLY,
        ) as libc::c_int;
        if fd < 0 {
            return;
        }
        let mut api = UffdioApi {
            api: UFFD_API,
            features: UFFD_FEATURE_WP_ASYNC,
            ioctls: 0,
        };
        if libc::ioctl(fd, UFFDIO_API, &mut api) != 0 {
            libc::close(fd);
            return;
        }
        TOUCHED_PAGES_ONLY.store(fd, std::sync::atomic::Ordering::Relaxed);
    }
    for (start, end) in loaded_segments(ReleasedSegment::Registered) {
        register_touched_pages_only(start, end - start);
    }
}

/// The userfaultfd descriptor `map_touched_pages_only` registers mappings with, or `NO_FD`.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
static TOUCHED_PAGES_ONLY: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(NO_FD);

/// No userfaultfd descriptor: the kernel lacks it or start-up has not opened it.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const NO_FD: libc::c_int = -1;

/// Registers the mapping at `start` for write protection, which turns off fault-around in it
/// (`map_touched_pages_only`); nothing when no descriptor is open. The kernel registers whole
/// pages only, and a mapping spans its last partial page, so `length` is rounded up to it: a
/// compile-cache entry is mapped at its file's length, and with that length every
/// registration had failed, so reading one record faulted in the whole entry (V8-v7 RegExp's
/// 266 KiB, while its heap was at its peak).
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn register_touched_pages_only(start: usize, length: usize) {
    let length = length.next_multiple_of(page_size());
    /// `struct uffdio_register` from `<linux/userfaultfd.h>`.
    #[repr(C)]
    struct UffdioRegister {
        start: u64,
        len: u64,
        mode: u64,
        ioctls: u64,
    }
    const UFFDIO_REGISTER_MODE_WP: u64 = 1 << 1;
    /// `_IOWR(UFFDIO, _UFFDIO_REGISTER, struct uffdio_register)`.
    const UFFDIO_REGISTER: libc::c_ulong = 0xc020_aa00;
    let fd = TOUCHED_PAGES_ONLY.load(std::sync::atomic::Ordering::Relaxed);
    if fd == NO_FD {
        return;
    }
    let mut range = UffdioRegister { start: start as u64, len: length as u64, mode: UFFDIO_REGISTER_MODE_WP, ioctls: 0 };
    // SAFETY: the ioctl reads and writes only `range`; a failed registration leaves the
    // mapping with fault-around.
    unsafe {
        libc::ioctl(fd, UFFDIO_REGISTER, &mut range);
    }
}

#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
pub fn map_touched_pages_only() {}

#[cfg(all(unix, not(all(target_os = "linux", target_arch = "x86_64"))))]
pub fn map_read_only_file(fd: libc::c_int, length: usize) -> Option<usize> {
    // SAFETY: a fresh read-only private mapping of an open file.
    let address = unsafe { libc::mmap(std::ptr::null_mut(), length, libc::PROT_READ, libc::MAP_PRIVATE, fd, 0) };
    (address != libc::MAP_FAILED).then_some(address as usize)
}

#[cfg(all(unix, not(all(target_os = "linux", target_arch = "x86_64"))))]
pub fn unmap_tracked_mapping(start: usize, length: usize) {
    // SAFETY: the caller owns the mapping.
    unsafe {
        libc::munmap(start as *mut libc::c_void, length);
    }
}

/// The host's action at a run's work-paced boundaries (`quench_runtime::clock::set_run_pace_boundary`):
/// the main image's read-only pages leave, so the resident code is what the run touched since
/// the last boundary, its working set, not every page it ever touched; the pages it needs again
/// refault from the image. The pace is engine work, so a run releases at the same points on every
/// host. Darwin's libraries need no release: their text is the shared cache's, mapped once for
/// every process (a census of this task's own page table finds no library text resident beyond
/// the main image's `__TEXT`, and advising their segments frees none of it).
///
/// Measured on the experiment build (aarch64 Darwin, no-JIT V8-v7 richards, 10 interleaved
/// pairs of the same build with the boundary installed and not, 2026-11-29): peak RSS median
/// 17.15 -> 15.81 MiB (17.02-18.73 -> 15.78-17.91), the peak moving from the run's end to its
/// first quarter second, where the warmup faults its code in between the first boundaries (20 ms
/// of work is about 110 ms of a richards run); a 30M-iteration fixed-work run's CPU time
/// unchanged (0.84 s both) and the benchmark's user time 2.01 s both, score within the host's
/// noise (medians 2600 vs 2624). The default and `--u-jit` runs fall with it (median 22.9 ->
/// 21.2 and 22.8 -> 21.2 MiB).
///
/// `QUENCH_TRACE=rss-phases` reports the resident and work-clock readings before (`pace`) and
/// after (`released`) each release: on the experiment build a richards no-JIT run releases
/// 16.8 MiB resident to 7.5 MiB at its first boundary, and its peak is set before that
/// boundary by the warmup, which faults in about 10 MiB of the main image's `__TEXT` while
/// the work clock advances only 41K units (one lane fuel batch; M4, 2026-11-29).
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
pub fn at_run_pace() {
    phase_peak("pace");
    darwin::release_main_text();
    phase_peak("released");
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

#[cfg(all(test, target_os = "linux", target_arch = "x86_64"))]
mod tests {
    /// A private file mapping's written page is a private copy, left out of the runs; a page
    /// read and a page never touched both still hold the file's contents.
    #[test]
    fn file_page_runs_leave_out_written_pages() {
        use std::io::Write;
        let page = super::page_size();
        let pages = 3;
        let path = std::env::temp_dir().join(format!("quench-file-page-runs-{}", std::process::id()));
        std::fs::File::create(&path).and_then(|mut file| file.write_all(&vec![1; page * pages])).unwrap();
        let file = std::fs::File::open(&path).unwrap();
        // SAFETY: a fresh private mapping of the file, unmapped below.
        let start = unsafe {
            use std::os::fd::AsRawFd;
            libc::mmap(
                std::ptr::null_mut(),
                page * pages,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE,
                file.as_raw_fd(),
                0,
            )
        };
        assert_ne!(start, libc::MAP_FAILED);
        let start = start as usize;
        // SAFETY: both pages lie in the mapping above.
        unsafe {
            std::ptr::write_volatile((start + page) as *mut u8, 2);
            std::ptr::read_volatile((start + 2 * page) as *const u8);
        }
        let runs = super::file_page_runs(start, start + page * pages);
        // SAFETY: the mapping above, no longer used.
        unsafe {
            libc::munmap(start as *mut libc::c_void, page * pages);
        }
        std::fs::remove_file(&path).unwrap();
        assert_eq!(runs, [(start, start + page), (start + 2 * page, start + 3 * page)]);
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


