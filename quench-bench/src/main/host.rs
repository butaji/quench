use crate::*;

pub(crate) fn host_snapshot() -> HostSnapshot {
    let (load_average, load_average_error) = capture_load_average();
    let (top_cpu_consumers, process_list_error) = capture_cpu_consumers();
    HostSnapshot {
        captured_unix_ns: now_ns(),
        load_average,
        load_average_error,
        top_cpu_consumers,
        process_list_error,
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn capture_load_average() -> (Option<LoadAverage>, Option<String>) {
    let output = Command::new("sysctl").args(["-n", "vm.loadavg"]).output();
    match output {
        Ok(output) if output.status.success() => {
            let text = String::from_utf8_lossy(&output.stdout);
            match parse_load_average(&text) {
                Some(load) => (Some(load), None),
                None => (None, Some(format!("cannot parse sysctl output: {text}"))),
            }
        }
        Ok(output) => (None, Some(command_failure("sysctl", &output))),
        Err(error) => (None, Some(error.to_string())),
    }
}

#[cfg(target_os = "linux")]
pub(crate) fn capture_load_average() -> (Option<LoadAverage>, Option<String>) {
    match fs::read_to_string("/proc/loadavg") {
        Ok(text) => match parse_load_average(&text) {
            Some(load) => (Some(load), None),
            None => (None, Some("cannot parse /proc/loadavg".to_string())),
        },
        Err(error) => (None, Some(error.to_string())),
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub(crate) fn capture_load_average() -> (Option<LoadAverage>, Option<String>) {
    (
        None,
        Some("load average capture is unsupported on this platform".into()),
    )
}

/// Load averages in the output: one, five and fifteen minutes.
const LOAD_AVERAGE_FIELDS: usize = 3;
/// Bytes in one kibibyte, the unit that the platform tools report memory in.
pub(crate) const KIBIBYTE: u64 = 1024;

pub(crate) fn parse_load_average(text: &str) -> Option<LoadAverage> {
    let values = text
        .split(|character: char| {
            !character.is_ascii_digit() && character != '.' && character != '-'
        })
        .filter(|value| !value.is_empty())
        .take(LOAD_AVERAGE_FIELDS)
        .map(str::parse::<f64>)
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    let [one_minute, five_minutes, fifteen_minutes]: [f64; 3] = values.try_into().ok()?;
    [one_minute, five_minutes, fifteen_minutes]
        .iter()
        .all(|value| value.is_finite() && *value >= 0.0)
        .then_some(LoadAverage {
            one_minute,
            five_minutes,
            fifteen_minutes,
        })
}

pub(crate) fn capture_cpu_consumers() -> (Vec<CpuConsumer>, Option<String>) {
    let output = Command::new("ps")
        .args(["-A", "-o", "pid=,pcpu=,stat=,comm="])
        .output();
    match output {
        Ok(output) if output.status.success() => {
            let text = String::from_utf8_lossy(&output.stdout);
            (parse_cpu_consumers(&text), None)
        }
        Ok(output) => (Vec::new(), Some(command_failure("ps", &output))),
        Err(error) => (Vec::new(), Some(error.to_string())),
    }
}

pub(crate) fn command_failure(command: &str, output: &Output) -> String {
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    if stderr.is_empty() {
        format!("{command} exited with {}", output.status)
    } else {
        stderr
    }
}

pub(crate) fn parse_cpu_consumers(text: &str) -> Vec<CpuConsumer> {
    let mut consumers = text
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let pid = fields.next()?.parse().ok()?;
            let cpu_percent = fields.next()?.parse::<f64>().ok()?;
            let state = fields.next()?;
            let command = fields.collect::<Vec<_>>().join(" ");
            (!state.starts_with('Z')
                && !command.is_empty()
                && cpu_percent.is_finite()
                && cpu_percent >= 0.0)
                .then_some(CpuConsumer {
                    pid,
                    cpu_percent,
                    command,
                })
        })
        .collect::<Vec<_>>();
    consumers.sort_unstable_by(|left, right| {
        right
            .cpu_percent
            .total_cmp(&left.cpu_percent)
            .then_with(|| left.pid.cmp(&right.pid))
    });
    consumers.truncate(HOST_CPU_CONSUMER_LIMIT);
    consumers
}

/// Field of `git ls-tree` output that names the object: mode, type, object, path.
const LS_TREE_OBJECT_FIELD: usize = 2;

pub(crate) fn corpus_record(suite: Suite, selected: &[PathBuf]) -> CorpusRecord {
    let corpus = suite.corpus();
    let pinned_revision = command_output("git", &["ls-tree", "HEAD", "--", corpus])
        .split_whitespace()
        .nth(LS_TREE_OBJECT_FIELD)
        .map(str::to_string);
    let checkout_revision = command_output("git", &["-C", corpus, "rev-parse", "HEAD"])
        .lines()
        .next()
        .map(str::to_string);
    let checkout_clean = command_output("git", &["-C", corpus, "status", "--porcelain"]).is_empty();
    let expected = suite.fixtures().into_iter().collect::<BTreeSet<_>>();
    let actual = selected.iter().cloned().collect::<BTreeSet<_>>();
    CorpusRecord {
        pinned_revision,
        checkout_revision,
        checkout_clean,
        fixture_set_matches: expected == actual,
    }
}

pub(crate) fn source_identity() -> (String, bool) {
    let revision = command_output("git", &["rev-parse", "HEAD"])
        .lines()
        .next()
        .unwrap_or("")
        .to_string();
    let dirty =
        !command_output("git", &["status", "--porcelain", "--untracked-files=all"]).is_empty();
    (revision, dirty)
}

pub(crate) fn host_identity() -> HostRecord {
    let model = fs::read_to_string("/sys/devices/virtual/dmi/id/product_name")
        .ok()
        .map(|value| value.trim().to_string())
        .or_else(|| {
            command_output("sysctl", &["-n", "hw.model"])
                .lines()
                .next()
                .map(str::to_string)
        });
    let memory_bytes = host_memory_bytes();
    HostRecord {
        uname: command_output("uname", &["-a"]).trim().to_string(),
        rustc: command_output("rustc", &["-Vv"]).trim().to_string(),
        model,
        memory_bytes,
        memory_limit_bytes: cgroup_memory_limit_bytes(),
        cpu_quota: fs::read_to_string("/sys/fs/cgroup/cpu.max")
            .ok()
            .map(|value| value.trim().to_string()),
        logical_cpus: std::thread::available_parallelism().ok().map(usize::from),
        process_metrics_backend: if cfg!(target_os = "macos") {
            "macOS /usr/bin/time -l".into()
        } else if cfg!(target_os = "linux") {
            "Linux wait4 rusage (pidfd with polling fallback)".into()
        } else {
            "Unix wait4 rusage".into()
        },
    }
}

pub(crate) fn host_memory_bytes() -> Option<u64> {
    if cfg!(target_os = "linux") {
        return fs::read_to_string("/proc/meminfo")
            .ok()?
            .lines()
            .find_map(|line| line.strip_prefix("MemTotal:"))?
            .split_whitespace()
            .next()?
            .parse::<u64>()
            .ok()?
            .checked_mul(KIBIBYTE);
    }
    command_output("sysctl", &["-n", "hw.memsize"])
        .trim()
        .parse()
        .ok()
}

pub(crate) fn cgroup_memory_limit_bytes() -> Option<u64> {
    fs::read_to_string("/sys/fs/cgroup/memory.max")
        .ok()?
        .trim()
        .parse()
        .ok()
}

pub(crate) fn command_output(program: &str, args: &[&str]) -> String {
    Command::new(program)
        .args(args)
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
        .unwrap_or_default()
}
