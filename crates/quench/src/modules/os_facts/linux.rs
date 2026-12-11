//! Linux CPU and scheduler facts, following libuv's `/proc` and cgroup readers.
use super::{CpuInfo, CpuTimes};
use std::{collections::BTreeMap, path::Path};

const LINUX_KERNEL_MAX_CPUS: usize = 8192;
const LIBUV_MODEL_BUFFER_BYTES: usize = 64;
const LINUX_CPU_TICKS_PER_SECOND: u64 = 100;
const LINUX_CPU_TICK_MILLISECONDS: u64 = 1000 / LINUX_CPU_TICKS_PER_SECOND;
const CPU_STAT_FIELDS_THROUGH_IRQ: usize = 6;
const KILOHERTZ_PER_MEGAHERTZ: u64 = 1000;

/// The CPU rows of `/proc/stat`, by online CPU id: the slot of an id absent from the file is `None`.
fn stat_cpus(stat: &str) -> Vec<Option<CpuInfo>> {
    let mut cpus = Vec::new();
    for line in stat.lines() {
        let mut fields = line.split_whitespace();
        let Some(id) = fields
            .next()
            .and_then(|field| field.strip_prefix("cpu"))
            .and_then(|id| id.parse::<usize>().ok())
            .filter(|id| *id < LINUX_KERNEL_MAX_CPUS)
        else {
            continue;
        };
        let parsed: Option<Vec<u64>> = fields
            .take(CPU_STAT_FIELDS_THROUGH_IRQ)
            .map(|field| field.parse().ok())
            .collect();
        let Some(parsed) = parsed else { break };
        let [user, nice, sys, idle, _iowait, irq] = parsed.as_slice() else {
            break;
        };
        if cpus.len() <= id {
            cpus.resize_with(id + 1, || None);
        }
        cpus[id] = Some(CpuInfo {
            model: "unknown".to_owned(),
            speed: 0,
            times: CpuTimes {
                user: user * LINUX_CPU_TICK_MILLISECONDS,
                nice: nice * LINUX_CPU_TICK_MILLISECONDS,
                sys: sys * LINUX_CPU_TICK_MILLISECONDS,
                idle: idle * LINUX_CPU_TICK_MILLISECONDS,
                irq: irq * LINUX_CPU_TICK_MILLISECONDS,
            },
        });
    }
    cpus
}

/// Applies the `model name` of each `/proc/cpuinfo` processor block.
fn apply_models(cpus: &mut [Option<CpuInfo>], info: &str) {
    for block in info.split("\n\n") {
        let fields: BTreeMap<_, _> = block
            .lines()
            .filter_map(|line| line.split_once(':'))
            .map(|(name, value)| (name.trim(), value.trim()))
            .collect();
        let Some(cpu) = fields
            .get("processor")
            .and_then(|id| id.parse::<usize>().ok())
            .and_then(|id| cpus.get_mut(id)?.as_mut())
        else {
            continue;
        };
        if let Some(model) = fields
            .get("model name")
            .or_else(|| fields.get("cpu model"))
            .or_else(|| fields.get("cpu"))
        {
            let bytes = model.as_bytes();
            cpu.model =
                String::from_utf8_lossy(&bytes[..bytes.len().min(LIBUV_MODEL_BUFFER_BYTES - 1)])
                    .into_owned();
        }
    }
}

/// The current frequency of one CPU, in megahertz; zero when unreadable.
fn cpu_speed_megahertz(id: usize) -> u64 {
    std::fs::read_to_string(format!(
        "/sys/devices/system/cpu/cpu{id}/cpufreq/scaling_cur_freq"
    ))
    .ok()
    .and_then(|frequency| frequency.trim().parse::<u64>().ok())
    .unwrap_or(0)
        / KILOHERTZ_PER_MEGAHERTZ
}

/// Linux CPU facts follow libuv's online-CPU records, frequency source and
/// millisecond tick conversion, rather than inventing zero CPU-time snapshots.
pub(crate) fn cpus() -> Vec<CpuInfo> {
    let Ok(stat) = std::fs::read_to_string("/proc/stat") else {
        return Vec::new();
    };
    let mut cpus = stat_cpus(&stat);
    if let Ok(info) = std::fs::read_to_string("/proc/cpuinfo") {
        apply_models(&mut cpus, &info);
    }
    for (id, cpu) in cpus.iter_mut().enumerate() {
        if let Some(cpu) = cpu {
            cpu.speed = cpu_speed_megahertz(id);
        }
    }
    cpus.into_iter().flatten().collect()
}

/// Apply libuv's cgroup CPU quota after the scheduler affinity count.
pub(crate) fn available_parallelism() -> u64 {
    let mut set = unsafe { std::mem::zeroed::<libc::cpu_set_t>() };
    let affinity =
        if unsafe { libc::sched_getaffinity(0, std::mem::size_of_val(&set), &mut set) } == 0 {
            i64::from(unsafe { libc::CPU_COUNT(&set) })
        } else {
            unsafe { libc::sysconf(libc::_SC_NPROCESSORS_ONLN) }
        };
    let count = affinity.max(1) as u64;
    constrained_cpu()
        .filter(|quota| *quota > 0)
        .map_or(count, |quota| count.min(quota as u64))
}

fn constrained_cpu() -> Option<i64> {
    let source = std::fs::read_to_string("/proc/self/cgroup").ok()?;
    if let Some(relative) = source
        .strip_prefix("0::/")
        .and_then(|value| value.lines().next())
    {
        cgroup_v2_quota(relative)
    } else {
        cgroup_v1_quota(&source)
    }
}

/// The `cpu.max` quota of a cgroup v2 path and of each finite ancestor.
fn cgroup_v2_quota(relative: &str) -> Option<i64> {
    let mount = Path::new("/sys/fs/cgroup");
    let mut path = mount.join(relative);
    std::fs::read(path.join("cgroup.controllers")).ok()?;
    let mut quota = None;
    loop {
        if let Some((limit, period)) = read_cpu_max(&path) {
            // Node 26.12's libuv overwrites the quota at each finite ancestor.
            // It computes a minimum separately but returns the last quota.
            let value = limit.checked_div(period)?;
            quota = Some(if value == 0 { 1 } else { value });
        }
        if path == mount || !path.pop() {
            break;
        }
    }
    quota
}

fn read_cpu_max(path: &Path) -> Option<(i64, i64)> {
    std::fs::read_to_string(path.join("cpu.max"))
        .ok()
        .and_then(|value| {
            let mut fields = value.split_whitespace();
            Some((
                fields.next()?.parse::<i64>().ok()?,
                fields.next()?.parse::<i64>().ok()?,
            ))
        })
        .filter(|(_, period)| *period != 0)
}

/// The cgroup v1 CPU quota controller named in `/proc/self/cgroup`.
fn cgroup_v1_quota(source: &str) -> Option<i64> {
    // Preserve libuv's legacy controller lookup and file locations.
    let controller = source.split_once(":cpu,")?.1.lines().next()?;
    let root = Path::new("/sys/fs/cgroup").join(controller);
    let quota = read_i64(&root.join("cpu.cfs_quota_us"))?;
    let period = read_i64(&root.join("cpu.cfs_period_us"))?;
    quota.checked_div(period)
}

fn read_i64(path: &Path) -> Option<i64> {
    std::fs::read_to_string(path)
        .ok()?
        .trim()
        .parse::<i64>()
        .ok()
}
