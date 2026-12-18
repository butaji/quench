//! `quench-board --ab BASE_BIN NEW_BIN [benches...]`: two quench builds on the same benchmarks. Per
//! benchmark it prints NEW over BASE for startup wall time, peak RSS and wall time, then the board's
//! row for NEW against the best peer (lua5.4 and LuaJIT -joff) with its PASS/FAIL against the bars.
//! Benchmarks are AWFY names (`richards`) or paths; with none, the board's twelve run.

use std::path::PathBuf;

use super::{Engine, Options, Result2, awfy_dir, engines, measure_engine, row};

/// The benchmarks of `--ab` when none are named.
const BOARD_BENCHES: [&str; 12] = [
    "bounce", "deltablue", "json", "list", "mandelbrot", "nbody", "permute", "queens", "richards", "sieve", "storage", "towers",
];
const LUA_EXTENSION: &str = "lua";
const QUENCH_ENV: (&str, &str) = ("QUENCH_CORE_WORDS", "1");

/// The parsed arguments: the baseline and new quench binaries, and the benchmark files.
#[derive(Debug, PartialEq, Eq)]
pub struct Args {
    pub base: PathBuf,
    pub new: PathBuf,
    pub benches: Vec<PathBuf>,
}

/// Parses the arguments after `--ab`: `BASE_BIN NEW_BIN [benches...]`.
pub fn parse(args: &[String]) -> Result<Args, String> {
    let [base, new, named @ ..] = args else {
        return Err("needs BASE_BIN and NEW_BIN: --ab BASE_BIN NEW_BIN [benches...]".into());
    };
    let benches = if named.is_empty() {
        BOARD_BENCHES.iter().map(|b| bench_path(b)).collect()
    } else {
        named.iter().map(|b| bench_path(b)).collect()
    };
    Ok(Args { base: base.into(), new: new.into(), benches })
}

/// A benchmark named by its AWFY name, or a path when it has an extension.
fn bench_path(name: &str) -> PathBuf {
    let path = PathBuf::from(name);
    if path.extension().is_some() { path } else { awfy_dir().join(format!("{name}.{LUA_EXTENSION}")) }
}

/// Runs the A/B comparison. Returns whether every benchmark passes the bars against the best peer.
pub fn run(args: &Args, o: &Options) -> bool {
    let peers: Vec<Engine> = engines().into_iter().skip(1).collect();
    let new = quench_engine(&args.new);
    let base = quench_engine(&args.base);
    println!("A/B: NEW {} over BASE {}; bars vs best peer as quench-board", args.new.display(), args.base.display());
    let mut passed = 0;
    for file in &args.benches {
        let name = file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let (new_run, base_run) = (measure_engine(&new, file, o), measure_engine(&base, file, o));
        let peer_runs: Vec<Result2> = peers.iter().map(|e| measure_engine(e, file, o)).collect();
        println!("{}", over_base(&name, &new_run, &base_run));
        if row(&name, &new_run, &peer_runs) {
            passed += 1;
        }
    }
    println!("{passed}/{} pass all three bars", args.benches.len());
    passed == args.benches.len()
}

fn quench_engine(program: &PathBuf) -> Engine {
    Engine { program: program.clone(), flags: vec![], env: vec![QUENCH_ENV] }
}

/// The ratio NEW / BASE of startup wall time, peak RSS and wall time (below 1 is better), or the
/// run that failed.
fn over_base(name: &str, new: &Result2, base: &Result2) -> String {
    let ratio = |f: fn(&Result2) -> Option<f64>| match (f(new), f(base)) {
        (Some(n), Some(b)) => format!("{:.2}x", n / b),
        _ => "n/a".to_owned(),
    };
    let startup = |r: &Result2| r.startup.ok.then_some(r.startup.wall.as_secs_f64());
    let rss = |r: &Result2| r.measured.ok.then_some(r.measured.max_rss_kb as f64);
    let time = |r: &Result2| r.measured.ok.then_some(r.measured.wall.as_secs_f64());
    format!("{name:<11} NEW/BASE startup {} RSS {} time {}", ratio(startup), ratio(rss), ratio(time))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn parses_the_two_binaries_and_named_benches() {
        let args = parse(&words(&["base", "new", "richards", "/tmp/x.lua"])).expect("valid");
        assert_eq!(args.base, PathBuf::from("base"));
        assert_eq!(args.new, PathBuf::from("new"));
        assert_eq!(args.benches, vec![awfy_dir().join("richards.lua"), PathBuf::from("/tmp/x.lua")]);
    }

    #[test]
    fn defaults_to_the_board_benches() {
        let args = parse(&words(&["base", "new"])).expect("valid");
        assert_eq!(args.benches.len(), BOARD_BENCHES.len());
        assert_eq!(args.benches.len(), 12);
    }

    #[test]
    fn needs_both_binaries() {
        assert!(parse(&words(&["only-one"])).is_err());
        assert!(parse(&[]).is_err());
    }
}
