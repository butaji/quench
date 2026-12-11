//! The box's memory for the shard compiles: the rustc processes' out-of-memory order, the waits that keep the
//! shards within the memory the box has, and the peak a shard's rustc reaches (`shard_compile`).

use super::*;

/// Makes shard rustc `pid` the kernel's first out-of-memory victim (`oom_score_adj` 1000), and each shard started
/// before it a later one (40 lower per shard), so the kernel kills the shard with the least work done. The floor is 850:
/// every shard must still outscore a runtime crate holding two thirds of the box's memory (a floor of 400 let the
/// kernel kill quench-runtime-engine instead, which failed the build).
/// The stencils build beside the runtime crates (`quench-stencils`): a shard killed for memory is compiled again
/// (`compile`), where a killed runtime crate would fail the build.
pub(super) fn yield_to_oom_killer(pid: u32) {
    let mut order = OOM_ORDER
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    order.push(pid);
    for (rank, running) in order.iter().rev().enumerate() {
        let adj = OOM_SCORE_FIRST
            .saturating_sub(OOM_SCORE_STEP * rank)
            .max(OOM_SCORE_FLOOR);
        let _ = fs::write(format!("/proc/{running}/oom_score_adj"), adj.to_string());
    }
}

/// The running shard rustc processes, oldest first (`yield_to_oom_killer`).
pub(super) static OOM_ORDER: std::sync::Mutex<Vec<u32>> = std::sync::Mutex::new(Vec::new());

/// The shard compiles running now (`wait_for_memory`).
pub(super) static IN_FLIGHT: AtomicUsize = AtomicUsize::new(0);

/// One shard compile in flight; dropping it ends it.
pub(super) struct Flight;

impl Drop for Flight {
    fn drop(&mut self) {
        IN_FLIGHT.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Waits, while another shard compiles, until the box's available memory is at least `need` (one shard's rustc is
/// `SHARD_MEMORY`). The runtime crates compile beside the stencils and grow past what the box had when the
/// workers were counted (`memory_workers`); a shard started into that is killed and compiled again alone,
/// which costs its whole compile twice (2026-11-22: one in two hot edits on the 4-core, 15 GB box).
pub(super) fn wait_for_memory(need: u64) -> Flight {
    while IN_FLIGHT.load(Ordering::SeqCst) > 0 && available_memory() < need {
        thread::sleep(std::time::Duration::from_millis(MEMORY_POLL_MS));
    }
    IN_FLIGHT.fetch_add(1, Ordering::SeqCst);
    Flight
}

/// The box's available memory in bytes (`MemAvailable`), unbounded where unknown.
pub(super) fn available_memory() -> u64 {
    fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|info| {
            info.lines().find_map(|line| {
                line.strip_prefix("MemAvailable:")?
                    .trim()
                    .strip_suffix("kB")?
                    .trim()
                    .parse::<u64>()
                    .ok()
            })
        })
        .map_or(u64::MAX, |kib| kib << KIB_SHIFT)
}

/// Process `pid`'s peak resident set so far in bytes (`VmHWM`), 0 once it is gone.
pub(super) fn high_water(pid: u32) -> u64 {
    fs::read_to_string(format!("/proc/{pid}/status"))
        .ok()
        .and_then(|status| {
            status.lines().find_map(|line| {
                line.strip_prefix("VmHWM:")?
                    .trim()
                    .strip_suffix("kB")?
                    .trim()
                    .parse::<u64>()
                    .ok()
            })
        })
        .map_or(0, |kib| kib << KIB_SHIFT)
}

/// Waits, with no shard in flight, until the box's available memory is at least `need`, for at most ten minutes:
/// the runtime crates compiling beside a shard rerun alone hold memory a shard cannot wait out by count.
pub(super) fn wait_for_free_memory(need: u64) {
    let start = std::time::Instant::now();
    while available_memory() < need
        && start.elapsed() < std::time::Duration::from_secs(FREE_MEMORY_WAIT_SECS)
    {
        thread::sleep(std::time::Duration::from_millis(MEMORY_POLL_MS));
    }
}

/// Held for reading by every shard compile, and for writing by the rerun of one the kernel killed.
pub(super) static MEMORY: std::sync::RwLock<()> = std::sync::RwLock::new(());

/// Whether rustc ended by a signal (the kernel's out-of-memory kill is SIGKILL).
pub(super) fn killed(status: &std::process::ExitStatus) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        status.signal().is_some()
    }
    #[cfg(not(unix))]
    {
        let _ = status;
        false
    }
}

/// What one shard's rustc may reach, in bytes: the workers the box's memory holds (`memory_workers`).
/// Measured: no shard of the per-row step dispatch (`staged::step_of`) peaked past 2.6 GB on the 15 GB, 4-core box
/// (2026-11-20), so a worker per core fits; a shard killed for memory is compiled again alone (`compile`).
pub(super) const SHARD_MEMORY: u64 = 3 << 30;

/// How many shard rustc processes the box's available memory holds, at least one. The runtime crates that cargo
/// builds beside the shards are not reserved for: each shard waits for its own measured peak before it starts
/// (`compile`), and the kernel kills a shard, not a runtime crate, when they grow past the box (`yield_to_oom_killer`);
/// reserving the engine's 9.2 GB for the whole build left one worker and the shards serial.
pub(super) fn memory_workers() -> usize {
    usize::try_from(available_memory() / SHARD_MEMORY)
        .unwrap_or(usize::MAX)
        .max(1)
}
