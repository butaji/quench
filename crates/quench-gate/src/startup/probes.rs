use super::*;

/// The size in bytes of each function symbol of `host`, by mangled name (symbols sharing a name
/// add up).
pub(super) fn function_sizes(
    config: &Config,
    host: &Path,
) -> Result<BTreeMap<String, u64>, String> {
    let listing = process::run(
        config
            .command("nm")
            .arg("-S")
            .arg("--defined-only")
            .arg(host),
    )?;
    if !listing.success {
        return Err(listing.excerpt());
    }
    let mut sizes = BTreeMap::new();
    for line in listing.stdout.lines() {
        if let [_, size, kind, name] = line.split_whitespace().collect::<Vec<_>>()[..]
            && matches!(kind, "t" | "T" | "w" | "W")
            && let Ok(size) = u64::from_str_radix(size, NM_SIZE_RADIX)
        {
            *sizes.entry(name.to_owned()).or_insert(0) += size;
        }
    }
    Ok(sizes)
}

/// The functions with instructions in a cachegrind output file.
pub(super) fn executed_functions(text: &str) -> std::collections::BTreeSet<&str> {
    let mut executed = std::collections::BTreeSet::new();
    let mut function = None;
    for line in text.lines() {
        if let Some(name) = line.strip_prefix("fn=") {
            function = Some(name);
        } else if let (Some(name), Some(count)) = (function, line.split_whitespace().nth(1))
            && line.starts_with(|c: char| c.is_ascii_digit())
            && count != "0"
        {
            executed.insert(name);
        }
    }
    executed
}

/// The kilobytes of `host`'s own functions one run of `host mode script` executes, under cachegrind.
pub(super) fn touched_text_kb(
    config: &Config,
    host: &Path,
    mode: &str,
    script: &Path,
    scratch: &Path,
    sizes: &BTreeMap<String, u64>,
) -> Result<u64, String> {
    let out = scratch.join("cachegrind.out");
    let mut command = config.command("valgrind");
    command
        .arg("--tool=cachegrind")
        .arg("--cache-sim=no")
        .arg("--demangle=no")
        .arg(format!("--cachegrind-out-file={}", out.display()))
        .args((mode != INTERPRETER).then_some("--smc-check=all"))
        .arg(host)
        .args((mode != DEFAULT_MODE).then_some(mode))
        .arg(script);
    environment(&mut command, mode, scratch);
    let run = process::run(&mut command)?;
    if !run.success {
        return Err(format!(
            "{} {mode} {} failed under cachegrind\n{}",
            host.display(),
            script.display(),
            run.excerpt()
        ));
    }
    let text = fs::read_to_string(&out).map_err(|error| format!("{}: {error}", out.display()))?;
    let _ = fs::remove_file(&out);
    Ok(executed_functions(&text)
        .into_iter()
        .filter_map(|name| sizes.get(name))
        .sum::<u64>()
        / BYTES_PER_KB)
}

/// The `rusage` of a finished child, laid out as glibc's `struct rusage` on 64-bit Linux.
#[repr(C)]
#[derive(Default)]
pub(super) struct Rusage {
    utime: [c_long; 2],
    stime: [c_long; 2],
    pub(super) maxrss: c_long,
    _rest: [c_long; 13],
}

unsafe extern "C" {
    pub(super) fn wait4(
        pid: c_int,
        status: *mut c_int,
        options: c_int,
        rusage: *mut Rusage,
    ) -> c_int;
}

/// The first argument of a re-run of this gate binary that measures one child (`measure_child`): then the file to
/// write its peak to and the command.
pub(super) const MEASURE_RSS: &str = "--measure-rss";

/// The peak resident set of one run of `host mode script`, in kilobytes. A child's `ru_maxrss`
/// starts at the high-water mark of the process that spawned it (Linux carries it through `exec`),
/// and this gate grows past the runs it measures (35 MB after reading cachegrind output), so a fresh
/// copy of this binary spawns the run (`measure_child`). The output goes to files in `scratch`.
pub(super) fn peak_rss_kb(
    config: &Config,
    host: &Path,
    mode: &str,
    script: &Path,
    scratch: &Path,
) -> Result<u64, String> {
    let open = |name: &str| {
        File::create(scratch.join(name))
            .map_err(|error| format!("{}: {error}", scratch.join(name).display()))
    };
    let out = scratch.join("peak_rss_kb");
    let gate = env::current_exe().map_err(|error| format!("current_exe: {error}"))?;
    let mut command = config.command(gate);
    command
        .arg(MEASURE_RSS)
        .arg(&out)
        .arg(host)
        .args((mode != DEFAULT_MODE).then_some(mode))
        .arg(script)
        .stdout(open("stdout")?)
        .stderr(open("stderr")?);
    environment(&mut command, mode, scratch);
    let status = command
        .status()
        .map_err(|error| format!("cannot run {}: {error}", host.display()))?;
    check_measured_exit(host, mode, script, status)?;
    let text = fs::read_to_string(&out).map_err(|error| format!("{}: {error}", out.display()))?;
    text.trim()
        .parse()
        .map_err(|error| format!("{}: {error}", out.display()))
}

/// Fails unless the measured child (`host mode script`) exited successfully.
pub(super) fn check_measured_exit(
    host: &Path,
    mode: &str,
    script: &Path,
    status: std::process::ExitStatus,
) -> Result<(), String> {
    if status.success() {
        return Ok(());
    }
    Err(format!(
        "{} {mode} {} exited with {status}",
        host.display(),
        script.display()
    ))
}
