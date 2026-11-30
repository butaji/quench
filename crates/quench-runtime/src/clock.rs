//! The clocks the engine and its host read, in one place (M6, P6 work clock).
//!
//! By default every reader gets the operating system's clocks. Under `QUENCH_DEV=virtual-clock`
//! the JavaScript-visible clocks (`Date.now`, `performance.now`, `process.hrtime`, timers) read
//! one virtual clock instead: it starts at a fixed instant, moves forward a fixed step on each
//! read, and jumps to the next timer when the event loop would otherwise wait. `Math.random`
//! then starts from a fixed seed. A run's instruction count no longer depends on how fast the
//! host is, so A/B comparisons can trust small deltas. Scores printed in this mode measure
//! virtual time and must not be used.
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// How far the virtual clock moves on each read: enough that two reads differ, as
/// benchmark harnesses divide by elapsed time.
const VIRTUAL_STEP_NS: u64 = 100_000;
/// Where virtual wall time starts: 2026-01-01T00:00:00Z.
const VIRTUAL_EPOCH_SECS: u64 = 1_767_225_600;
/// The `Math.random` seed under the virtual clock (any odd value).
const VIRTUAL_RANDOM_SEED: u64 = 0x9E37_79B9_7F4A_7C15;

static VIRTUAL_NS: AtomicU64 = AtomicU64::new(0);

/// Whether a build-time evaluation watches the program's inputs from its environment
/// (`watch_inputs`): strict AOT runs an entry at build time, and a run that read the clock
/// (`CapabilityId::ClockMillis`), the local time zone or `Math.random` computed values a later
/// run would not. The host's own clock reads (its event loop's) are no input of the program.
static INPUTS_WATCHED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The first input a watched run read (`note_input`).
static FIRST_INPUT: std::sync::Mutex<Option<&'static str>> = std::sync::Mutex::new(None);

/// Starts watching the process's environment inputs (`note_input`), for the rest of the process.
pub fn watch_inputs() {
    INPUTS_WATCHED.store(true, Ordering::Relaxed);
}

/// Notes a read of an input from the environment, `what`, while inputs are watched: one
/// relaxed load otherwise.
#[inline]
pub fn note_input(what: &'static str) {
    if INPUTS_WATCHED.load(Ordering::Relaxed) {
        note_watched_input(what);
    }
}

/// The watched half of `note_input`, out of line so a run that watches nothing (every run but a
/// strict AOT build) pays the one load and branch, not the lock's code in its clock read.
#[cold]
#[inline(never)]
fn note_watched_input(what: &'static str) {
    FIRST_INPUT.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get_or_insert(what);
}

/// The first environment input a watched run read, if any.
pub fn first_input() -> Option<&'static str> {
    *FIRST_INPUT.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Whether the JavaScript-visible clocks are virtual (`QUENCH_DEV=virtual-clock`), read once.
pub fn is_virtual() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::trace::Dev::VirtualClock.on())
}

/// The instant the virtual clock counts from, taken on first use.
fn virtual_base() -> Instant {
    static BASE: OnceLock<Instant> = OnceLock::new();
    *BASE.get_or_init(Instant::now)
}

/// Nanoseconds of virtual time after a read, which moves the clock one step.
fn virtual_tick() -> u64 {
    VIRTUAL_NS.fetch_add(VIRTUAL_STEP_NS, Ordering::Relaxed) + VIRTUAL_STEP_NS
}

/// The monotonic instant now.
pub fn instant_now() -> Instant {
    if is_virtual() {
        virtual_base() + Duration::from_nanos(virtual_tick())
    } else {
        Instant::now()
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
        if unsafe { libc::clock_gettime(libc::CLOCK_REALTIME, &mut time) } == 0 && time.tv_sec >= 0 {
            return time.tv_sec as f64 * 1000.0 + time.tv_nsec as f64 / 1e6;
        }
    }
    system_now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs_f64() * 1000.0
}

/// A monotonic clock in nanoseconds (`CLOCK_MONOTONIC` by default); `None` where unavailable.
pub fn monotonic_ns() -> Option<f64> {
    if is_virtual() {
        // Offset by a day so that origins taken from it are never zero.
        return Some(86_400.0 * 1e9 + virtual_tick() as f64);
    }
    #[cfg(unix)]
    {
        let mut time: libc::timespec = unsafe { std::mem::zeroed() };
        if unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut time) } != 0 {
            return None;
        }
        Some(time.tv_sec as f64 * 1_000_000_000.0 + time.tv_nsec as f64)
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
/// allocates little still moves it; identical on every run of the same program. A host that
/// sets a pace boundary (`set_run_pace_boundary`) sees it once per `PACE_WORK`.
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
#[inline(always)]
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

/// Backward jumps a general-loop frame takes between charges to the work clock.
const GENERAL_JUMP_BATCH: u32 = 64;

#[thread_local]
static GENERAL_JUMPS_LEFT: std::cell::Cell<u32> = std::cell::Cell::new(GENERAL_JUMP_BATCH);

/// Work, in typical-host nanoseconds, of lowering one bytecode instruction into a lane view
/// (`ProgramEntry::store_lane_view`): the view is built once per function, at its first call,
/// and a warmup's first calls lower every function it reaches.
const WORK_PER_LOWERED_INSTRUCTION: u64 = 200;

/// Work, in typical-host nanoseconds, of one page the process has faulted in (`note_lowered`).
/// A warmup runs code it has never run before, and the page faults that map that code are what
/// its time goes to -- an M4 richards no-JIT entry faulted in 10.2 MiB in 4 ms, about 2 us a
/// page -- while no backward jump, call or allocation there charges the clock.
const WORK_PER_FAULT: u64 = 2_000;

/// The process's fault count when the clock last charged for its faults.
static FAULTS_CHARGED: AtomicU64 = AtomicU64::new(0);

/// The pages faulted in since the clock last charged for them.
#[cfg(target_os = "macos")]
fn faults_since_charged() -> u64 {
    let mut info = std::mem::MaybeUninit::<libc::proc_taskinfo>::uninit();
    let bytes = size_of::<libc::proc_taskinfo>() as libc::c_int;
    // SAFETY: the kernel writes at most `bytes` to the correctly sized output.
    let written = unsafe { libc::proc_pidinfo(libc::getpid(), libc::PROC_PIDTASKINFO, 0, info.as_mut_ptr().cast(), bytes) };
    if written != bytes {
        return 0;
    }
    // SAFETY: the API returned the complete initialized structure.
    let faults = unsafe { info.assume_init() }.pti_faults.max(0) as u64;
    faults.saturating_sub(FAULTS_CHARGED.swap(faults, Ordering::Relaxed))
}

/// The pages faulted in since the clock last charged for them; none are read elsewhere.
#[cfg(not(target_os = "macos"))]
fn faults_since_charged() -> u64 {
    0
}

/// Charges the work clock for lowering a function of `instructions` bytecode instructions
/// into its lane view, once, at its first call (`ProgramEntry::store_lane_view`), and for the
/// pages the process has faulted in since the last such charge: a warmup's first calls lower
/// and run every function they reach, faulting in the interpreter's own code as they go, and a
/// page it faults in is charged where it happened, so a host's pace can release that code
/// while the warmup is still running it.
#[inline]
pub fn note_lowered(instructions: usize) {
    let faults = if phase() == Phase::Run { 0 } else { faults_since_charged() };
    charge_work(faults.saturating_mul(WORK_PER_FAULT) + (instructions as u64).saturating_mul(WORK_PER_LOWERED_INSTRUCTION));
}

/// One taken backward jump in the general loop (`Vm::note_back_edge`), charged as the lane
/// charges its own (`WORK_PER_BACKEDGE` each). The general loop charged no work before an
/// entry's first execution: an M4 richards no-JIT entry ran ten megabytes of straight-line
/// code there in two milliseconds and advanced the clock not at all, so no pace boundary could
/// release the text it faulted in. A thread-local decrement; every `GENERAL_JUMP_BATCH` jumps
/// charge their work at once.
#[inline]
pub fn note_general_jump() {
    let left = GENERAL_JUMPS_LEFT.get();
    if left > 1 {
        GENERAL_JUMPS_LEFT.set(left - 1);
    } else {
        GENERAL_JUMPS_LEFT.set(GENERAL_JUMP_BATCH);
        charge_work(u64::from(GENERAL_JUMP_BATCH) * WORK_PER_BACKEDGE);
    }
}

/// One interpreter lane run that has left to the general loop (batched like `note_step`).
#[inline(always)]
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
/// A charge that passes the bound (`bound_work`) runs its callback, once, and one that reaches
/// the pace (`set_run_pace_boundary`) calls it: two policies on the one clock, the first a
/// build-time run's budget and the second a host's repeated boundary.
pub fn charge_work(units: u64) {
    let now = WORK.fetch_add(units, Ordering::Relaxed).saturating_add(units);
    if now > WORK_BOUND.load(Ordering::Relaxed) && WORK_BOUND.swap(u64::MAX, Ordering::Relaxed) != u64::MAX {
        if let Some(reached) = WORK_BOUND_REACHED.get() {
            reached();
        }
    }
    if now >= NEXT_PACE.load(Ordering::Relaxed) {
        pace_boundary(now);
    }
}

/// The work clock reading past which `charge_work` runs `WORK_BOUND_REACHED`; none by default.
static WORK_BOUND: AtomicU64 = AtomicU64::new(u64::MAX);
static WORK_BOUND_REACHED: OnceLock<Box<dyn Fn() + Send + Sync>> = std::sync::OnceLock::new();

/// Runs `reached` once the work clock passes `units` more than it reads now: a bound in the
/// run's own work, charged at the same points on every run and host, so the run it ends is
/// the same everywhere (a build-time evaluation's, `quench::aot::prefix`).
pub fn bound_work(units: u64, reached: impl Fn() + Send + Sync + 'static) {
    if WORK_BOUND_REACHED.set(Box::new(reached)).is_ok() {
        WORK_BOUND.store(now_work().saturating_add(units), Ordering::Relaxed);
    }
}

/// The engine work between a run's pace boundaries (`set_run_pace_boundary`), in typical-host
/// nanoseconds: 20 ms.
pub const PACE_WORK: u64 = 20_000_000;

/// The engine work between pace boundaries while a process boots and warms up
/// (`Phase::Warmup`), in typical-host nanoseconds: 150 us. A boot restores and links the
/// runtime it starts from, and its entry's first calls lower and run functions the process has
/// never run, faulting the interpreter's own code in: on an M4 a richards no-JIT entry faulted
/// in 10.2 MiB in 4 ms (16.4 MiB peak against a 9 MiB working set). A boundary every few
/// hundred microseconds keeps the code the warmup faults in to the working set; past the
/// warmup the run reuses that code and the 20 ms pace fits it.
pub const WARMUP_PACE_WORK: u64 = 150_000;

/// Backward jumps a lane takes per safepoint visit while the process warms up
/// (`Phase::Warmup`): 512.
pub const WARMUP_FUEL_BATCH: u32 = 512;

/// The work a process's boot and warmup own, in typical-host nanoseconds (`Phase::Warmup`):
/// `PACE_WORK` of it, one run's pace. Past it the run reuses the code that warmup faulted, and
/// the run's own pace fits the text it leaves between two boundaries.
pub const WARMUP_WORK: u64 = 20_000_000;

/// Where a process is in its life, as its work clock reads it: booting and warming up, or
/// running. Each has the pace and the lane fuel batch that fit how fast it faults code in
/// (`pace_work`, `lane_fuel`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    Warmup,
    Run,
}

/// The phase the process is in (`Phase`).
#[inline]
pub fn phase() -> Phase {
    phase_at(now_work())
}

/// The phase the work clock reads at `now` (`Phase`).
fn phase_at(now: u64) -> Phase {
    if now < WARMUP_WORK { Phase::Warmup } else { Phase::Run }
}

/// The fuel batch a lane run takes to its next safepoint visit: `warmup_batch` or `run_batch`
/// by the process's phase. A safepoint is the finest point a host's pace can act at, so the
/// phase's batch sets how finely a host can release the code that phase faults in
/// (`dispatch_fast::lane_fuel`).
#[inline]
pub fn lane_fuel(warmup_batch: u32, run_batch: u32) -> u32 {
    match phase() {
        Phase::Warmup => warmup_batch,
        Phase::Run => run_batch,
    }
}

/// The pace the clock is at, `now` units of work in: the warmup's finer one while the process
/// is booting and warming up, the run's after.
fn pace_work(now: u64) -> u64 {
    match phase_at(now) {
        Phase::Warmup => WARMUP_PACE_WORK,
        Phase::Run => PACE_WORK,
    }
}

/// What a run does at each pace boundary (`set_run_pace_boundary`), set once by the embedding.
static PACE_BOUNDARY: OnceLock<fn()> = std::sync::OnceLock::new();

/// The work clock reading of the next pace boundary, or `u64::MAX` until an embedding sets one:
/// the pace is work, not wall time, so a run reaches the same boundaries on every host, and a
/// run whose host sets none never takes the boundary call. It is its own policy, not a
/// `bound_work` that re-arms: a build-time evaluation's bound and a host's pace can be armed in
/// the same process (`quench compile` evaluates its program's start), and each has one home.
static NEXT_PACE: AtomicU64 = AtomicU64::new(u64::MAX);

/// Sets the action a run takes at each pace boundary; the first call wins.
pub fn set_run_pace_boundary(action: fn()) {
    if PACE_BOUNDARY.set(action).is_ok() {
        NEXT_PACE.store(WARMUP_PACE_WORK, Ordering::Relaxed);
    }
}

/// Passes the pace boundary at `now` and calls the action: out of line, so the batched charge
/// paths pay one load and one compare until the clock reaches it.
#[cold]
#[inline(never)]
fn pace_boundary(now: u64) {
    let pace = pace_work(now);
    NEXT_PACE.store(now - now % pace + pace, Ordering::Relaxed);
    if let Some(action) = PACE_BOUNDARY.get() {
        action();
    }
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

/// The fixed `Math.random` seed under the virtual clock.
pub fn fixed_random_seed() -> Option<u64> {
    is_virtual().then_some(VIRTUAL_RANDOM_SEED)
}
