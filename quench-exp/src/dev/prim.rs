//! `qx prim [--rebase] [NAME...]`: the Ir one iteration of each primitive loop (`bench/prims/`)
//! costs the engine, against lua5.4 and luajit -joff, whose numbers never change and are cached
//! in `bench/prims/base.txt`. An iteration's Ir is (Ir(N2) - Ir(N1)) / (N2 - N1) with the empty
//! loop's iteration taken off, from callgrind on small N: seconds, and exact.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::build::ENGINE;
use super::session::root;
use super::perf;
use super::session::Session;
use super::valgrind::ir_all;

const DIR: &str = "bench/prims";
const BASE: &str = "bench/prims/base.txt";
/// The loop every other primitive's iteration is measured net of.
const EMPTY: &str = "loop";
const N1: u64 = 1_000;
const N2: u64 = 21_000;
/// The goal: half the better Lua's Ir per iteration.
pub const TARGET: f64 = 0.5;
/// Measure another engine binary than the one beside `qx`: `qx prim --engine PATH ...`.
const ENGINE_FLAG: &str = "--engine";
const REBASE: &str = "--rebase";
const COUNTER_FLAG: &str = "--counter";
const LUA: &[&str] = &["lua5.4"];
const JIT: &[&str] = &["luajit", "-joff"];

/// Every primitive loop's name, sorted.
pub fn names() -> Result<Vec<String>, String> {
    let dir = root().join(DIR);
    let entries = std::fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut names: Vec<String> = entries
        .filter_map(|e| e.ok()?.path().to_str().and_then(|p| p.strip_suffix(".lua").map(String::from)))
        .filter_map(|p| Path::new(&p).file_name().map(|n| n.to_string_lossy().into_owned()))
        .collect();
    names.sort();
    Ok(names)
}

/// Ir per iteration of each of `names` under `engine` (a command and its leading arguments), the
/// empty loop included: all runs at once.
fn per_iteration(engine: &[&str], names: &[String], counter: Counter) -> Result<BTreeMap<String, f64>, String> {
    let file = |n: &String| root().join(DIR).join(format!("{n}.lua")).to_string_lossy().into_owned();
    let jobs: Vec<(PathBuf, Vec<String>)> = names
        .iter()
        .flat_map(|n| [N1, N2].map(|k| (PathBuf::from(engine[0]), engine[1..].iter().map(|s| s.to_string()).chain([file(n), k.to_string()]).collect())))
        .collect();
    let ir = run_jobs(&jobs, counter)?;
    Ok(names.iter().zip(ir.chunks(2)).map(|(n, w)| (n.clone(), (w[1] as f64 - w[0] as f64) / (N2 - N1) as f64)).collect())
}

/// Each primitive's iteration net of the empty loop's; the empty loop itself raw.
fn net(raw: &BTreeMap<String, f64>) -> BTreeMap<String, f64> {
    let empty = raw.get(EMPTY).copied().unwrap_or(0.0);
    raw.iter().map(|(n, &v)| (n.clone(), if n == EMPTY { v } else { v - empty })).collect()
}

/// The measured iteration costs of `names` (and the empty loop) under `engine`, net.
fn net_ir(engine: &[&str], names: &[String], counter: Counter) -> Result<BTreeMap<String, f64>, String> {
    let mut all = names.to_vec();
    if !all.iter().any(|n| n == EMPTY) {
        all.push(EMPTY.into());
    }
    Ok(net(&per_iteration(engine, &all, counter)?))
}

/// The cached baselines: name -> (lua5.4, luajit -joff), computed and saved when `rebase`d or absent.
fn baselines(rebase: bool) -> Result<BTreeMap<String, (f64, f64)>, String> {
    let path = root().join(BASE);
    if !rebase && let Ok(text) = std::fs::read_to_string(&path) {
        return Ok(text.lines().filter_map(|l| {
            let [n, a, b] = l.split_whitespace().collect::<Vec<_>>()[..] else { return None };
            Some((n.to_string(), (a.parse().ok()?, b.parse().ok()?)))
        }).collect());
    }
    let all = names()?;
    let (lua, jit) = (net_ir(LUA, &all, Counter::Callgrind)?, net_ir(JIT, &all, Counter::Callgrind)?);
    let base: BTreeMap<_, _> = lua.iter().map(|(n, &l)| (n.clone(), (l, jit[n]))).collect();
    let text: String = base.iter().map(|(n, (l, j))| format!("{n} {l:.1} {j:.1}\n")).collect();
    std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(base)
}

/// The engine beside `qx`.
pub fn engine() -> Result<PathBuf, String> {
    Ok(std::env::current_exe().map_err(|e| e.to_string())?.with_file_name(ENGINE))
}

/// Prints the table for `names` measured on `engine`.
pub fn table(engine: &Path, names: &[String], rebase: bool, counter: Counter) -> Result<(), String> {
    let base = baselines(rebase)?;
    let engine_cmd = [&*engine.to_string_lossy()];
    let mine = net_ir(&engine_cmd, names, counter).or_else(|e| match counter {
        Counter::Instructions => {
            eprintln!("{e}; counting with callgrind");
            net_ir(&engine_cmd, names, Counter::Callgrind)
        }
        _ => Err(e),
    })?;
    println!("{:<14} {:>10} {:>10} {:>10} {:>10} {:>7}", "primitive", ENGINE, "lua5.4", "luajit-joff", "target", "x best");
    for n in names {
        let (l, j) = base.get(n).copied().ok_or_else(|| format!("no baseline for {n}: qx prim --rebase"))?;
        let (best, q) = (l.min(j), mine[n]);
        let ratio = q / best;
        let won = if ratio <= TARGET { " won" } else { "" };
        println!("{n:<14} {q:>10.1} {l:>10.1} {j:>10.1} {:>10.1} {ratio:>7.2}{won}", best * TARGET);
    }
    Ok(())
}

pub fn command(args: &[String]) -> Result<(), String> {
    let rebase = args.iter().any(|a| a == REBASE);
    let counter = match args.iter().position(|a| a == COUNTER_FLAG).and_then(|i| args.get(i + 1)).map(String::as_str) {
        Some("instructions") => Counter::Instructions,
        Some("static") => return Err("static costs are per program: qx cost FILE".into()),
        _ => Counter::Callgrind,
    };
    let args: Vec<String> = args.iter().enumerate().filter(|(i, a)| *a != COUNTER_FLAG && !(*i > 0 && args[i - 1] == COUNTER_FLAG)).map(|(_, a)| a.clone()).collect();
    let args = &args[..];
    let (engine_path, rest) = match args {
        [flag, path, rest @ ..] if flag == ENGINE_FLAG => (PathBuf::from(path), rest),
        _ => (engine()?, args),
    };
    let mut names: Vec<String> = rest.iter().filter(|a| *a != REBASE).cloned().collect();
    if names.is_empty() {
        names = self::names()?;
    }
    table(&engine_path, &names, rebase, counter)
}

/// What counts a run's instructions.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Counter {
    /// The cost model over the compiled program (`qx cost`): nothing runs.
    Static,
    /// User instructions retired, from `perf_event_open`: exact and fast, where the host has a PMU.
    Instructions,
    /// callgrind's Ir: exact everywhere, slower.
    Callgrind,
}

/// A measurement and the counter that made it (`Instructions` falls back to `Callgrind`).
pub struct Measured {
    pub per_iteration: f64,
    pub counter: Counter,
}

/// Runs `jobs` and counts each with `counter`: callgrind on all cores, perf one after another
/// (a counter is the process's, so the runs may not overlap).
fn run_jobs(jobs: &[(PathBuf, Vec<String>)], counter: Counter) -> Result<Vec<u64>, String> {
    match counter {
        Counter::Instructions => jobs.iter().map(|(p, a)| perf::instructions(p, a)).collect(),
        _ => ir_all(jobs),
    }
}

/// The static cost of the program `name` net of the empty loop's.
fn static_cost(name: &str) -> Result<f64, String> {
    let mut s = Session::with_disk_lua()?;
    let costs = super::opcost::OpCosts::load()?;
    let mut total = |n: &str| -> Result<f64, String> {
        let file = root().join(DIR).join(format!("{n}.lua"));
        let proto = s.compile_lua(&std::fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))?, n)?;
        Ok(super::cost::reports(&mut s.vm, &proto, &costs).iter().map(|r| f64::from(r.cost)).sum())
    };
    Ok(total(name)? - total(EMPTY)?)
}

/// Cost of one iteration of primitive `name` on the engine beside `qx`, net of the empty loop.
pub fn measure(name: &str, counter: Counter) -> Result<Measured, String> {
    if counter == Counter::Static {
        return Ok(Measured { per_iteration: static_cost(name)?, counter });
    }
    let engine = engine()?.to_string_lossy().into_owned();
    let names = [name.to_string()];
    match net_ir(&[&engine], &names, counter) {
        Ok(m) => Ok(Measured { per_iteration: m[name], counter }),
        Err(_) if counter == Counter::Instructions => {
            let m = net_ir(&[&engine], &names, Counter::Callgrind)?;
            Ok(Measured { per_iteration: m[name], counter: Counter::Callgrind })
        }
        Err(e) => Err(e),
    }
}
