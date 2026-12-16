//! The clocks the engine and its host read, and the seed of `Math.random`, in one place (M6, P6 work clock).
//!
//! By default every reader gets the operating system's clocks. Under `Clock::Virtual` (chosen
//! through `experiments`, `--virtual-clock` on the CLI) the JavaScript-visible clocks (`Date.now`, `performance.now`, `process.hrtime`, timers) read
//! one virtual clock instead: it starts at a fixed instant, moves forward a fixed step on each
//! read, and jumps to the next timer when the event loop would otherwise wait. `Math.random`
//! then starts from a fixed seed. A run's instruction count no longer depends on how fast the
//! host is, so A/B comparisons can trust small deltas. Scores printed in this mode measure
//! virtual time and must not be used.
use quench_stack::lazy::{Block, SharedLazy};
use std::convert::Infallible;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::units::MILLISECONDS_PER_SECOND;

/// How far the virtual clock moves on each read: enough that two reads differ, as
/// benchmark harnesses divide by elapsed time.
const VIRTUAL_STEP_NS: u64 = 100_000;
/// Where virtual wall time starts: 2026-01-01T00:00:00Z.
const VIRTUAL_EPOCH_SECS: u64 = 1_767_225_600;
/// The `Math.random` seed under the virtual clock (any odd value).
const VIRTUAL_RANDOM_SEED: u64 = 0x9E37_79B9_7F4A_7C15;

static VIRTUAL_NS: AtomicU64 = AtomicU64::new(0);
/// Nanoseconds in a millisecond, as the float clock readings count them.
const NANOSECONDS_PER_MILLISECOND: f64 = 1e6;
/// Nanoseconds in a second, as the float clock readings count them.
use crate::units::NANOSECONDS_PER_SECOND_F64;
/// Where the monotonic clock's virtual origin sits: a day of nanoseconds past zero.
const VIRTUAL_MONOTONIC_ORIGIN_NS: f64 = 86_400.0 * NANOSECONDS_PER_SECOND_F64;

/// The clock the JavaScript-visible readings come from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Clock {
    /// The operating system's clocks.
    #[default]
    Real,
    /// A deterministic clock: it moves a fixed step per read and jumps to the next timer.
    Virtual,
}

/// Whether the JavaScript-visible clocks are virtual.
pub fn is_virtual() -> bool {
    crate::experiments::get().clock == Clock::Virtual
}

/// The instant the virtual clock counts from, taken on first use.
fn virtual_base() -> Instant {
    static BASE: SharedLazy<VirtualBase> = SharedLazy::new(());
    match BASE.demand(()) {
        Ok(base) => *base,
        Err(never) => match *never {},
    }
}

/// The virtual clock's origin: the host instant taken when the clock is first read.
struct VirtualBase;

impl Block for VirtualBase {
    type Source = ();
    type Ready = Instant;
    type Ctx<'c> = ();
    type Error = Infallible;

    fn materialize((): &(), (): ()) -> Result<Instant, Infallible> {
        Ok(host_instant())
    }
}

/// Nanoseconds of virtual time after a read, which moves the clock one step.
fn virtual_tick() -> u64 {
    VIRTUAL_NS.fetch_add(VIRTUAL_STEP_NS, Ordering::Relaxed) + VIRTUAL_STEP_NS
}

/// The host's real monotonic instant, never virtual: deadlines a thread blocks on and diagnostic
/// timings, which must agree with the operating system's sleeps.
pub fn host_instant() -> Instant {
    Instant::now()
}

/// The monotonic instant now.
pub fn instant_now() -> Instant {
    if is_virtual() {
        virtual_base() + Duration::from_nanos(virtual_tick())
    } else {
        host_instant()
    }
}

/// The wall-clock time now.
pub fn system_now() -> SystemTime {
    if is_virtual() {
        UNIX_EPOCH + Duration::from_secs(VIRTUAL_EPOCH_SECS) + Duration::from_nanos(virtual_tick())
    } else {
        SystemTime::now()
    }
}

/// Milliseconds since the Unix epoch, as `Date.now` reads them.
pub fn unix_millis() -> f64 {
    // One `CLOCK_REALTIME` read, as `SystemTime::now` makes, without its `Duration` steps.
    #[cfg(unix)]
    if !is_virtual() {
        let mut time: libc::timespec = unsafe { std::mem::zeroed() };
        // SAFETY: `time` is a valid out-pointer for the call.
        if unsafe { libc::clock_gettime(libc::CLOCK_REALTIME, &mut time) } == 0 && time.tv_sec >= 0
        {
            return time.tv_sec as f64 * MILLISECONDS_PER_SECOND
                + time.tv_nsec as f64 / NANOSECONDS_PER_MILLISECOND;
        }
    }
    system_now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
        * MILLISECONDS_PER_SECOND
}

/// A monotonic clock in nanoseconds (`CLOCK_MONOTONIC` by default); `None` where unavailable.
pub fn monotonic_ns() -> Option<f64> {
    if is_virtual() {
        // Offset by a day so that origins taken from it are never zero.
        return Some(VIRTUAL_MONOTONIC_ORIGIN_NS + virtual_tick() as f64);
    }
    #[cfg(unix)]
    {
        let mut time: libc::timespec = unsafe { std::mem::zeroed() };
        if unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut time) } != 0 {
            return None;
        }
        Some(time.tv_sec as f64 * NANOSECONDS_PER_SECOND_F64 + time.tv_nsec as f64)
    }
    #[cfg(not(unix))]
    {
        None
    }
}

/// Work done by every heap in the process, in typical-host nanoseconds (`now_work`).
static WORK: AtomicU64 = AtomicU64::new(0);

/// The engine work clock: a monotone count of work done, in typical-host nanoseconds, that
/// any policy may read in place of wall time (GC pacing, RC epochs, allocator release, code
/// aging). It advances at each collection by the mutator work since the previous one
/// (weight allocated) and the collection's own work (weight it traced), and between
/// collections by native calls (`note_step`), lane runs (`note_lane_run`) and lane loop
/// iterations (`note_backedges`, once per fuel batch of backward jumps), so code that
/// allocates little still moves it; identical on every run of the same program.
/// One relaxed load.
pub fn now_work() -> u64 {
    WORK.load(Ordering::Relaxed)
}

/// Slow-path steps (`note_step`) between charges to the work clock.
const STEP_BATCH: u32 = 1024;
/// Work, in typical-host nanoseconds, of one native library call (~100-400 instructions).
const WORK_PER_STEP: u64 = 60;
/// Work of one interpreter lane run, charged when it leaves (`note_lane_run`).
const WORK_PER_LANE_RUN: u64 = 400;

#[thread_local]
static STEPS_LEFT: std::cell::Cell<u32> = std::cell::Cell::new(STEP_BATCH);

/// One native library call (`Vm::call_native`): with lane runs (`note_lane_run`) the
/// mutator term of the work clock, charged only where execution already pays a call, so the
/// lane's hot loops and the general loop's steps pay nothing. A thread-local decrement;
/// every `STEP_BATCH` calls charge their work at once.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn note_step() {
    let left = STEPS_LEFT.get();
    if left > 1 {
        STEPS_LEFT.set(left - 1);
    } else {
        STEPS_LEFT.set(STEP_BATCH);
        charge_work(u64::from(STEP_BATCH) * WORK_PER_STEP);
    }
}

#[thread_local]
static LANE_RUNS_LEFT: std::cell::Cell<u32> = std::cell::Cell::new(LANE_RUN_BATCH);
/// Lane runs between charges to the work clock.
const LANE_RUN_BATCH: u32 = 256;
/// Work, in typical-host nanoseconds, of one loop iteration in the lane.
const WORK_PER_BACKEDGE: u64 = 10;
/// Credit `count` backward jumps a lane run took (its safepoint, once per fuel batch).
#[inline]
pub fn note_backedges(count: u32) {
    charge_work(u64::from(count) * WORK_PER_BACKEDGE);
}

/// One interpreter lane run that has left to the general loop (batched like `note_step`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn note_lane_run() {
    let left = LANE_RUNS_LEFT.get();
    if left > 1 {
        LANE_RUNS_LEFT.set(left - 1);
    } else {
        LANE_RUNS_LEFT.set(LANE_RUN_BATCH);
        charge_work(u64::from(LANE_RUN_BATCH) * WORK_PER_LANE_RUN);
    }
}

/// Adds `units` of work to the work clock (`now_work`); heaps call it once per collection.
pub fn charge_work(units: u64) {
    WORK.fetch_add(units, Ordering::Relaxed);
}

/// Under the virtual clock, moves virtual time forward to `due` (a waiting event loop's next
/// timer) and returns true, so the loop runs the timer without sleeping; false otherwise.
pub fn skip_to(due: Instant) -> bool {
    if !is_virtual() {
        return false;
    }
    let target = due.saturating_duration_since(virtual_base()).as_nanos() as u64;
    VIRTUAL_NS.fetch_max(target, Ordering::Relaxed);
    true
}

/// The seed of a VM's `Math.random` xorshift state: fixed under the virtual clock, else drawn
/// from the process's random hash keys (which the standard library takes from the OS), so each
/// VM, like each Node process, has its own sequence. Never zero, which xorshift never leaves.
pub fn random_seed() -> u64 {
    use std::hash::BuildHasher as _;
    if is_virtual() {
        return VIRTUAL_RANDOM_SEED;
    }
    std::collections::hash_map::RandomState::new().hash_one(system_now()) | 1
}
