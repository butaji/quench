//! When the read-only pages leave: the hold that keeps them (`hold_read_only_pages`), the
//! release pace on the engine's work clock, and the once-per-interval releases at compile
//! boundaries.

/// A release and the refaults of the code a run touches again after it cost about 1.2 ms
/// (about 730 pages at 1.7 µs, the lodash npm scenario, x86_64 VM, 2026-10-19). Releases after
/// library loads (`release_read_only_pages_after_load`) and at code generation's compile
/// boundary (`at_compile_phase`) each come at most once per this interval; the encoding
/// boundary releases at every compile,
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
pub(super) const LOAD_RELEASE_INTERVAL: u64 = 100_000_000;

/// The engine work (`quench_runtime::clock::now_work`) before which this process releases no
/// read-only pages (`hold_read_only_pages`).
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
static HELD_UNTIL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Keeps every read-only page this process maps until the run has done `work` more engine
/// work (`u64::MAX`: for its life). A process that dumps its runtime
/// holds them for its life: finding the segments to release runs the loader's callback
/// (`loaded_segments`), whose frame leaves the loader's addresses in stack slots that a later
/// value copied whole (padding included) carries into the dump. A run that maps its runtime
/// (`NodeHost::adopt_process`) holds them for one release pace (`LOAD_RELEASE_INTERVAL`): the
/// start-up releases drop the bootstrap's code, which such a run never touches, so they would
/// only refault the pages its own start touched (P0 hello, x86_64, best of 60, 2026-11-29:
/// 5.3 -> 4.1 ms, minor faults 2,300 -> 1,256, max RSS 3.4 -> 4.8 MB).
pub fn hold_read_only_pages(work: u64) {
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    HELD_UNTIL.store(
        quench_runtime::clock::now_work().saturating_add(work),
        std::sync::atomic::Ordering::Relaxed,
    );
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
pub(super) fn end_adopted_hold() -> bool {
    use std::sync::atomic::Ordering::Relaxed;
    let until = HELD_UNTIL.load(Relaxed);
    until != u64::MAX
        && quench_runtime::clock::now_work() < until
        && HELD_UNTIL
            .compare_exchange(until, 0, Relaxed, Relaxed)
            .is_ok()
}

/// Whether the read-only pages stay (`hold_read_only_pages`).
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub(super) fn held() -> bool {
    quench_runtime::clock::now_work() < HELD_UNTIL.load(std::sync::atomic::Ordering::Relaxed)
}

/// `hold_read_only_pages`'s span for a run that maps its runtime.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub const ADOPTED_HOLD_WORK: u64 = LOAD_RELEASE_INTERVAL;
#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
pub const ADOPTED_HOLD_WORK: u64 = 0;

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

/// The compile-phase releases paced by `LOAD_RELEASE_INTERVAL` (`at_compile_phase`). Only code
/// generation's is paced; the encoding boundary releases at every compile.
#[derive(Clone, Copy)]
pub(super) enum CompileRelease {
    CodeGeneration,
}

impl CompileRelease {
    #[cfg_attr(
        not(all(target_os = "linux", target_arch = "x86_64")),
        allow(dead_code)
    )]
    const COUNT: usize = 1;
}

/// When each compile-phase release last ran, indexed by `CompileRelease`.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
static LAST_COMPILE_RELEASES: std::sync::Mutex<[Option<u64>; CompileRelease::COUNT]> =
    std::sync::Mutex::new([None; CompileRelease::COUNT]);

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub(super) fn release_once_per_interval(release: CompileRelease, action: fn()) {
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
pub(super) fn release_once_per_interval(_: CompileRelease, _: fn()) {}

/// The work clock (`quench_runtime::clock::now_work`) at the last release of the read-only pages.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
static LAST_RELEASE_WORK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Whether the read-only pages left, by any release, less than `RUN_CODE_RELEASE_WORK` of
/// engine work ago: the collection pace follows work done, not wall time, so a run releases
/// at the same collections on every host and under callgrind.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub(super) fn released_within_pace() -> bool {
    let last = LAST_RELEASE_WORK.load(std::sync::atomic::Ordering::Relaxed);
    quench_runtime::clock::now_work().saturating_sub(last) < RUN_CODE_RELEASE_WORK
}

/// Whether the read-only pages left, by any release, less than `interval` of engine work ago.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub(super) fn released_within(interval: u64) -> bool {
    let last = LAST_RELEASE_WORK.load(std::sync::atomic::Ordering::Relaxed);
    RELEASED_ONCE.load(std::sync::atomic::Ordering::Relaxed)
        && quench_runtime::clock::now_work().saturating_sub(last) < interval
}

/// Whether the read-only pages have left once.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
static RELEASED_ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether the process's release pace (`LOAD_RELEASE_INTERVAL`) has passed since the
/// read-only pages last left, by any release.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub(super) fn release_due() -> bool {
    !released_within(LOAD_RELEASE_INTERVAL)
}

/// Records that the read-only pages left now: the release pace counts from here.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub(super) fn record_release() {
    LAST_RELEASE_WORK.store(
        quench_runtime::clock::now_work(),
        std::sync::atomic::Ordering::Relaxed,
    );
    RELEASED_ONCE.store(true, std::sync::atomic::Ordering::Relaxed);
}
