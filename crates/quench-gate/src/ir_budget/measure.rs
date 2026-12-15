use super::callgrind::Dump;
use crate::ir::Ir;
use super::*;

/// Instructions per iteration of each op, in `ops` order (every op of ops.js when empty). Each op
/// runs in its own callgrind process, `config.jobs` at a time: in one shared process a JIT op's
/// count depended on the ops before it (TOD-2178 at 1f3cf0c878: b-jit alone vs shared geomean
/// 1.075, 71 of 311 rows off by more than 5%; default v_nullish 20 alone, 466 shared), so the
/// tier-order verdicts and the measured tier costs followed run order, not the op.
pub(super) fn measure(
    config: &Config,
    mode: &str,
    ops: &[String],
) -> Result<Vec<Measured>, String> {
    let names = if ops.is_empty() {
        listed(config)?
    } else {
        ops.to_vec()
    };
    let next = std::sync::atomic::AtomicUsize::new(0);
    let results: std::sync::Mutex<Vec<Option<Result<Measured, String>>>> =
        std::sync::Mutex::new((0..names.len()).map(|_| None).collect());
    std::thread::scope(|scope| {
        for _ in 0..config.jobs.max(1) {
            scope.spawn(|| {
                loop {
                    let index = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(name) = names.get(index) else { break };
                    let one = measure_named(config, mode, name);
                    results.lock().unwrap()[index] = Some(one);
                }
            });
        }
    });
    results
        .into_inner()
        .unwrap()
        .into_iter()
        .map(|one| one.unwrap_or_else(|| Err("op not run".to_owned())))
        .collect()
}

/// Measures one op in its own scratch directory under the target dir.
pub(super) fn measure_named(
    config: &Config,
    mode: &str,
    name: &String,
) -> Result<Measured, String> {
    let scratch = config
        .target
        .join("ir-budget")
        .join(format!("{}-{name}", mode.trim_start_matches('-')));
    measure_in(config, mode, std::slice::from_ref(name), &scratch).and_then(|mut measured| {
        measured
            .pop()
            .ok_or_else(|| format!("{name}: not measured"))
    })
}

/// Every op of ops.js, in its order (the runner's `--list`).
pub(super) fn listed(config: &Config) -> Result<Vec<String>, String> {
    let run = process::run(
        config
            .command(config.binary(NODE)?)
            .arg("--no-jit")
            .arg(RUNNER)
            .arg("--list")
            .env("QUENCH_DEV", "ir-mark"),
    )?;
    let names = runner_names(&run.stdout);
    if run.success && !names.is_empty() {
        Ok(names)
    } else {
        Err(format!("{RUNNER} --list failed\n{}", run.excerpt()))
    }
}

/// Instructions per iteration of each op one runner process measured, in run order.
pub(super) fn measure_in(
    config: &Config,
    mode: &str,
    ops: &[String],
    scratch: &Path,
) -> Result<Vec<Measured>, String> {
    let host = config.binary(NODE)?;
    let scratch = scratch.to_path_buf();
    let _ = fs::remove_dir_all(&scratch);
    fs::create_dir_all(&scratch).map_err(|error| format!("{}: {error}", scratch.display()))?;
    let mut command = callgrind_command(config, mode, ops, &host, &scratch);
    let run = process::run(&mut command)?;
    let names = runner_names(&run.stdout);
    if !run.success || names.is_empty() {
        return Err(format!(
            "{RUNNER} failed under callgrind\n{}",
            run.excerpt()
        ));
    }
    let totals = dumps(&scratch)?;
    let _ = fs::remove_dir_all(&scratch);
    let marks = MARKS_PER_PAIR * pairs(mode);
    if totals.len() < names.len() * marks {
        return Err(format!(
            "{} callgrind dumps for {} ops; expected {} marks each",
            totals.len(),
            names.len(),
            marks
        ));
    }
    Ok(names
        .into_iter()
        .enumerate()
        .map(|(index, name)| {
            let (count, split, records) = measured_window(&totals, marks, mode, index);
            (name, count, split, records)
        })
        .collect())
}

/// The valgrind command that runs the op runner under callgrind, dumping into `scratch`.
/// The valgrind command that runs the op runner under callgrind, dumping into `scratch`.
fn callgrind_command(
    config: &Config,
    mode: &str,
    ops: &[String],
    host: &Path,
    scratch: &Path,
) -> std::process::Command {
    let mut command = config.command("valgrind");
    command
        .arg("--tool=callgrind")
        .arg(format!("--dump-before={MARK}"))
        .arg("--dump-instr=no")
        .arg(format!(
            "--callgrind-out-file={}",
            scratch.join("cg.out").display()
        ))
        // JIT tiers patch the code they emitted (call links, stubs): valgrind must see each write.
        .args((mode != INTERPRETER).then_some("--smc-check=all"))
        .arg(host)
        .args((mode != DEFAULT_MODE).then_some(mode))
        .args(COLLECT.then_some("--expose-gc"))
        .arg(RUNNER)
        .arg(ITERATIONS.to_string())
        .args(ops);
    runner_env(&mut command, mode, scratch);
    command
}

/// The environment of one op runner process under callgrind.
fn runner_env(command: &mut std::process::Command, mode: &str, scratch: &Path) {
    command
        .env(
            "QUENCH_DEV",
            if mode == INTERPRETER {
                "ir-mark"
            } else {
                "ir-mark,sync-compile"
            },
        )
        .env(
            "IRBUDGET_WARMUP",
            if mode == INTERPRETER { "3" } else { "12" },
        )
        .env("IRBUDGET_PAIRS", pairs(mode).to_string())
        .env("QUENCH_COMPILE_CACHE", "")
        .env("QUENCH_STARTUP_SNAPSHOT", "off")
        .env("XDG_CACHE_HOME", scratch);
}

/// The `IRBUDGET` op names one runner process printed, in run order.
fn runner_names(stdout: &str) -> Vec<String> {
    stdout
        .lines()
        .filter_map(|line| line.strip_prefix(LINE_PREFIX))
        .map(str::to_owned)
        .collect()
}

/// The count, split and records of the op at `index`, from the cheapest pair of its windows.
fn measured_window(totals: &[Dump], marks: usize, mode: &str, index: usize) -> (f64, Split, f64) {
    // Dump k holds the counts from mark k-1 to mark k: per pair, op(n) then op(2n).
    let window = |offset: usize| {
        (0..pairs(mode))
            .map(|pair| &totals[index * marks + pair * MARKS_PER_PAIR + offset])
            .min_by_key(|dump| dump.total)
            .unwrap()
    };
    let (shorter, longer) = (window(SHORT_WINDOW), window(LONG_WINDOW));
    let records = (longer.entries as f64 - shorter.entries as f64) / ITERATIONS as f64;
    (
        Ir::per_iter(longer.total, shorter.total, ITERATIONS),
        split(shorter, longer),
        records,
    )
}
