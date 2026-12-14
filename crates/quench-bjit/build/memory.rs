//! The box's memory for the shard compiles: the rustc processes' out-of-memory order, the waits that keep the
//! shards within the memory the box has, and the peak a shard's rustc reaches (`shard_compile`).

use super::*;

/// The same ordered registry accounts for memory and retry priority.
struct Running {
    pid: u32,
    budget: u64,
}

static RUNNING: std::sync::Mutex<Vec<Running>> = std::sync::Mutex::new(Vec::new());

/// Hold the admission lock until the new process is visible to the next worker.
/// Otherwise concurrent starters all spend the same free memory.
pub(super) struct Admission {
    running: std::sync::MutexGuard<'static, Vec<Running>>,
    budget: u64,
}

pub(super) struct Flight(u32);

impl Admission {
    pub(super) fn started(mut self, pid: u32) -> Flight {
        self.running.push(Running {
            pid,
            budget: self.budget,
        });
        // Prefer retrying the newest shard to losing the runtime crate's compile.
        for (rank, job) in self.running.iter().rev().enumerate() {
            let adj = OOM_SCORE_FIRST
                .saturating_sub(OOM_SCORE_STEP * rank)
                .max(OOM_SCORE_FLOOR);
            let _ = fs::write(format!("/proc/{}/oom_score_adj", job.pid), adj.to_string());
        }
        Flight(pid)
    }
}

impl Drop for Flight {
    fn drop(&mut self) {
        RUNNING
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .retain(|job| job.pid != self.0);
    }
}

/// MemAvailable already excludes resident pages. Reserve only growth to each
/// worker's expected peak. Keep one worker able to make progress on small hosts.
fn fits(available: u64, need: u64, workers: impl Iterator<Item = (u64, u64)>) -> bool {
    let growth = workers.fold(0u64, |sum, (budget, rss)| {
        sum.saturating_add(budget.saturating_sub(rss))
    });
    need <= available.saturating_sub(growth)
}

pub(super) fn wait_for_memory(need: u64) -> Admission {
    loop {
        let running = RUNNING
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let workers = running
            .iter()
            .map(|job| (job.budget, resident(job.pid, "VmRSS:")));
        if running.is_empty() || fits(available_memory(), need, workers) {
            return Admission {
                running,
                budget: need,
            };
        }
        drop(running);
        thread::sleep(std::time::Duration::from_millis(MEMORY_POLL_MS));
    }
}

fn kib_field(text: &str, field: &str) -> Option<u64> {
    let value = text.lines().find_map(|line| line.strip_prefix(field))?;
    Some(
        value
            .trim()
            .strip_suffix("kB")?
            .trim()
            .parse::<u64>()
            .ok()?
            << KIB_SHIFT,
    )
}

pub(super) fn available_memory() -> u64 {
    fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|info| kib_field(&info, "MemAvailable:"))
        .unwrap_or(u64::MAX)
}

pub(super) fn resident(pid: u32, field: &str) -> u64 {
    fs::read_to_string(format!("/proc/{pid}/status"))
        .ok()
        .and_then(|status| kib_field(&status, field))
        .unwrap_or(0)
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
/// (`compile`), and the kernel kills a shard, not a runtime crate, when they grow past the box (`Admission::started`);
/// reserving the engine's 9.2 GB for the whole build left one worker and the shards serial.
pub(super) fn memory_workers() -> usize {
    usize::try_from(available_memory() / SHARD_MEMORY)
        .unwrap_or(usize::MAX)
        .max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reserve_growth_once_per_worker() {
        let workers = [(16, 4), (8, 12)];
        assert!(!fits(19, 8, workers.into_iter()));
        assert!(fits(20, 8, workers.into_iter()));
        assert!(fits(8, 8, [(16, 16)].into_iter()));
        assert_eq!(
            kib_field("VmHWM: 32 kB\nVmRSS: 12 kB", "VmRSS:"),
            Some(12 << KIB_SHIFT)
        );
    }
}
