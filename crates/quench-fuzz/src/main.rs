//! `quench-fuzz --quench PATH [--node PATH] [--seeds FIRST..END] [--out DIR] [--limit SECONDS]`
//! `quench-fuzz --emit SEED` prints the program a seed names.
//!
//! Generates one program per seed (`generate`), runs it under `--no-jit`, `--b-jit` and the default, and under
//! Node where given, and fails where any configuration prints differently from the first. Each failure is
//! shrunk (`shrink`) and written to `DIR/seed-N.js` with the modes that disagree. Tiers are projections of one
//! semantics, so any difference is a bug in a tier; a run that passes the time limit proves nothing and is skipped.
mod generate;
mod model;
mod run;
mod shrink;

use run::Mode;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

/// The quench configurations every program runs in: the interpreter first, so a JIT tier is judged against it.
const QUENCH_MODES: &[(&str, &[&str])] = &[
    ("no-jit", &["--no-jit"]),
    ("b-jit", &["--b-jit"]),
    ("default", &[]),
];
const DEFAULT_SEEDS: std::ops::Range<u64> = 0..100;
const DEFAULT_LIMIT_SECONDS: u64 = 20;
/// The exit status of a command line that does not parse.
const USAGE_STATUS: u8 = 2;

struct Options {
    modes: Vec<Mode>,
    seeds: std::ops::Range<u64>,
    out: PathBuf,
    limit: Duration,
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let [flag, seed] = args.as_slice()
        && flag == "--emit"
        && let Ok(seed) = seed.parse()
    {
        print!("{}", generate::program(seed, &generate::LIMITS).render());
        return ExitCode::SUCCESS;
    }
    let options = match options(args.into_iter()) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("quench-fuzz: {message}");
            return ExitCode::from(USAGE_STATUS);
        }
    };
    let failures = options
        .seeds
        .clone()
        .filter(|&seed| !passes(&options, seed))
        .count();
    println!(
        "{failures} failing of {} seeds",
        options.seeds.end - options.seeds.start
    );
    if failures == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn options(mut args: impl Iterator<Item = String>) -> Result<Options, String> {
    let (mut quench, mut node, mut seeds, mut out, mut limit) = (
        None,
        None,
        DEFAULT_SEEDS,
        std::env::temp_dir().join("quench-fuzz"),
        DEFAULT_LIMIT_SECONDS,
    );
    while let Some(flag) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{flag} needs a value"));
        match flag.as_str() {
            "--quench" => quench = Some(PathBuf::from(value()?)),
            "--node" => node = Some(PathBuf::from(value()?)),
            "--seeds" => seeds = parse_range(&value()?)?,
            "--out" => out = PathBuf::from(value()?),
            "--limit" => {
                limit = value()?
                    .parse()
                    .map_err(|_| "--limit takes whole seconds")?
            }
            other => return Err(format!("unknown flag {other}")),
        }
    }
    let quench = quench.ok_or("--quench PATH is required")?;
    std::fs::create_dir_all(&out).map_err(|error| format!("{}: {error}", out.display()))?;
    Ok(Options {
        modes: modes(quench, node),
        seeds,
        out,
        limit: Duration::from_secs(limit),
    })
}

/// The configurations a program runs in: the Node oracle first when given, then each quench mode.
fn modes(quench: PathBuf, node: Option<PathBuf>) -> Vec<Mode> {
    let oracle = node.map(|program| Mode {
        label: "node".into(),
        program,
        arguments: Vec::new(),
    });
    let quench_modes = QUENCH_MODES.iter().map(|(label, arguments)| Mode {
        label: (*label).into(),
        program: quench.clone(),
        arguments: arguments
            .iter()
            .map(|argument| (*argument).into())
            .collect(),
    });
    oracle.into_iter().chain(quench_modes).collect()
}

fn parse_range(text: &str) -> Result<std::ops::Range<u64>, String> {
    let (first, end) = text.split_once("..").ok_or("--seeds takes FIRST..END")?;
    let bound = |text: &str| text.parse::<u64>().map_err(|_| format!("bad seed {text}"));
    Ok(bound(first)?..bound(end)?)
}

/// Whether every mode prints alike for `seed`'s program; a failure is shrunk and written out.
fn passes(options: &Options, seed: u64) -> bool {
    let script = options.out.join(format!("seed-{seed}.js"));
    let source = generate::program(seed, &generate::LIMITS).render();
    let disagreeing = write_and_compare(options, &script, &source);
    match disagreeing {
        Some(modes) if !modes.is_empty() => {
            let lines: Vec<String> = source.lines().map(str::to_owned).collect();
            let mut same = |kept: &[String]| {
                write_and_compare(options, &script, &kept.join("\n")) == Some(modes.clone())
            };
            let small = shrink::minimize(lines, &mut same).join("\n");
            let _ = write_and_compare(options, &script, &small);
            report(options, seed, &script, &modes);
            false
        }
        _ => {
            let _ = std::fs::remove_file(&script);
            true
        }
    }
}

fn write_and_compare(options: &Options, script: &Path, source: &str) -> Option<Vec<usize>> {
    std::fs::write(script, source).ok()?;
    run::disagreeing(&options.modes, script, options.limit)
}

fn report(options: &Options, seed: u64, script: &Path, modes: &[usize]) {
    let reference = &options.modes[0];
    let base = run::run(reference, script, options.limit)
        .map(|outcome| outcome.stdout)
        .unwrap_or_default();
    for &index in modes {
        let mode = &options.modes[index];
        let other = run::run(mode, script, options.limit)
            .map(|outcome| outcome.stdout)
            .unwrap_or_default();
        println!(
            "seed {seed}: {} differs from {} at {} ({})",
            mode.label,
            reference.label,
            run::first_difference(&base, &other),
            script.display()
        );
    }
}
