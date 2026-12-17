//! When the read-only pages leave during a run: the release pace on the engine's work clock.

/// A release and the refaults of the code a run touches again after it cost about 1.2 ms
/// (about 730 pages at 1.7 µs, the lodash npm scenario, x86_64 VM, 2026-10-19). Native
/// compilations past the first few release at most once per this interval
/// (`at_native_compilation`), which bounds that cost to about 1% of a run's time. The interval
/// is engine work (`quench_runtime::clock::now_work`), not wall time, so a run releases at the
/// same points on every run and host.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub(super) const LOAD_RELEASE_INTERVAL: u64 = 100_000_000;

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
