//! `qx oracle`: every program of every corpus runs on every tier of the core and is diffed against its
//! oracle, the corpus's expected value (its first line's `; =>` or `-- =>`, or `bench/awfy/richards.expected`)
//! or else the CEK interpreter's output. A corpus's rows are the tiers that run it; a tier that cannot
//! run a corpus yet is not one of its rows (`random` has no CEK row: CEK is its oracle). Test262 runs
//! on the JS path, so its row is the sample of the existing runner.

use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use ql::kernel::{Value, text, write};

use super::laws::{LUA_ARGS, meta_run, mix_residual};
use super::lua_kernel::{compiled, expand, kq_term, kq_term_with};
use super::jstree;
use super::lpt::Times;
use super::parse;
use ql::qc::algebra;

/// One program of a corpus: its name, its KQ term's text, and its expected output (None: the CEK's).
struct Program {
    name: String,
    term: String,
    /// The term with the Lua arguments as a run-time value (`argv`, free): what P1 specializes.
    p1: Option<String>,
    want: Option<String>,
}

/// A cell's result: how many of the corpus's programs the tier shows their oracle's output for, and
/// the first diffs.
pub struct Cell {
    pub corpus: &'static str,
    pub tier: &'static str,
    pub pass: usize,
    pub total: usize,
    pub diffs: Vec<String>,
}

/// The outcome of a run as the output shows it: the value, or `error: MESSAGE`.
fn outcome(r: Result<Value, String>) -> String {
    r.map_or_else(|e| format!("error: {e}"), |v| text(&v))
}

fn cek(term: &str) -> String {
    outcome(ql::kernel::run_source(term.as_bytes()))
}

fn bc(term: &str) -> String {
    outcome(ql::kernel::run_bc_source(term.as_bytes()))
}

/// The partial evaluator's residual of `term` with nothing static, run on the CEK.
fn mix(term: &str) -> String {
    mix_residual(term, "()").map_or_else(|e| format!("error: {e}"), |r| cek(&write(&r)))
}

/// P1: the residual of the Lua program with its arguments dynamic, run with them bound at run time.
fn p1(p: &Program) -> String {
    let Some(term) = &p.p1 else { return "error: no P1 term".into() };
    match mix_residual(term, "()") {
        Ok(r) => cek(&format!("(let ((argv (quote ({}))))\n{})", LUA_ARGS.join(" "), write(&r))),
        Err(e) => format!("error: {e}"),
    }
}

fn on_cek(p: &Program) -> String {
    cek(&p.term)
}
fn on_bc(p: &Program) -> String {
    bc(&p.term)
}
fn on_meta(p: &Program) -> String {
    meta_run(&p.term)
}
fn on_mix(p: &Program) -> String {
    mix(&p.term)
}

/// A tier: it runs a program and shows its outcome.
type Tier = fn(&Program) -> String;
/// A corpus loader: its programs.
type Load = fn() -> Result<Vec<Program>, String>;

/// The tiers, by name. P1 (mix residual on bytecode) is one more row here, once it runs.
const TIERS: &[(&str, Tier)] = &[("cek", on_cek), ("meta", on_meta), ("bc", on_bc), ("mix", on_mix), ("p1", p1)];

/// The corpora: name, loader, and the tiers that run it.
const CORPORA: &[(&str, Load, &[&str])] = &[
    ("kq", kq, &["cek", "meta", "bc", "mix"]),
    ("residual", residual, &["cek", "bc"]),
    ("surface", surface, &["cek", "meta", "bc"]),
    ("lua", lua, &["cek", "bc", "p1"]),
    ("lua-prims", lua_prims, &["cek", "bc", "p1"]),
    ("js", js, &["cek", "bc"]),
    ("awfy", awfy_p1, &["cek", "bc", "p1"]),
    ("awfy-slow", awfy_slow, &["cek", "bc"]),
    ("random", random, &["meta", "bc"]),
];

/// The sources under `prefix`, in name order.
fn files(prefix: &str) -> Vec<(&'static str, &'static str)> {
    algebra::built_files().iter().filter(|(p, _)| p.starts_with(prefix)).copied().collect()
}

/// The value after `tag` on a file's first line, which every program of a corpus must have.
fn header(name: &str, text: &str, tag: &str) -> Result<String, String> {
    text.lines().next().and_then(|l| l.strip_prefix(tag)).map(|v| v.trim().to_owned()).ok_or_else(|| format!("{name}: no `{tag}` first line"))
}

fn kq() -> Result<Vec<Program>, String> {
    files("qc/kernel/tests/")
        .into_iter()
        .map(|(p, t)| Ok(Program { name: p.into(), term: t.into(), p1: None, want: Some(header(p, t, "; => ")?) }))
        .collect()
}

/// Hand-written residuals of AWFY-shaped code: the bytecode and the CEK run them (the mix tier would
/// specialize their static loops at compile time, which takes minutes).
fn residual() -> Result<Vec<Program>, String> {
    files("qc/kernel/residual/")
        .into_iter()
        .map(|(p, t)| Ok(Program { name: p.into(), term: t.into(), p1: None, want: Some(header(p, t, "; => ")?) }))
        .collect()
}

fn surface() -> Result<Vec<Program>, String> {
    files("qc/kernel/surface-tests/")
        .into_iter()
        .map(|(p, t)| Ok(Program { name: p.into(), term: expand(t)?, p1: None, want: Some(header(p, t, "; => ")?) }))
        .collect()
}

/// The Lua chunk `src`'s KQ term, and its output's expected text: the first line's `-- => ` value,
/// its `\n` and `\t` escapes read as newlines and tabs, and a final newline.
fn lua_program(name: &str, src: &[u8], want: String, args: &[&str]) -> Result<Program, String> {
    let tree = parse::tree("lua", src, name)?;
    Ok(Program { name: name.into(), term: kq_term(&tree, args)?, p1: Some(kq_term_with(&tree, "argv")?), want: Some(want) })
}

fn lua() -> Result<Vec<Program>, String> {
    lua_dir("lua-tests")
}

/// The one-line microbenchmarks of richards' hot operations (`qc/kernel/lua-prims`).
fn lua_prims() -> Result<Vec<Program>, String> {
    lua_dir("lua-prims")
}

fn lua_dir(sub: &str) -> Result<Vec<Program>, String> {
    let dir = format!("{}/qc/kernel/{sub}", env!("CARGO_MANIFEST_DIR"));
    let mut paths: Vec<_> = std::fs::read_dir(&dir).map_err(|e| format!("{dir}: {e}"))?.map(|e| e.map(|e| e.path())).collect::<Result<_, _>>().map_err(|e| e.to_string())?;
    paths.sort();
    paths
        .iter()
        .map(|path| {
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let src = std::fs::read(path).map_err(|e| format!("{name}: {e}"))?;
            let line = header(&name, &String::from_utf8_lossy(&src), "-- => ")?;
            lua_program(&name, &src, format!("{}\n", line.replace("\\n", "\n").replace("\\t", "\t")), LUA_ARGS)
        })
        .collect()
}

/// The JS scripts of `qc/kernel/js-tests`: each one's KQ term (`jstree`, then `js.qc`) and its expected output.
fn js() -> Result<Vec<Program>, String> {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/qc/kernel/js-tests");
    let mut paths: Vec<_> = std::fs::read_dir(dir).map_err(|e| format!("{dir}: {e}"))?.map(|e| e.map(|e| e.path())).collect::<Result<_, _>>().map_err(|e| e.to_string())?;
    paths.sort();
    paths
        .iter()
        .map(|path| {
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let src = std::fs::read(path).map_err(|e| format!("{name}: {e}"))?;
            let line = header(&name, &String::from_utf8_lossy(&src), "// => ")?;
            let tree = jstree::kq_tree(&src, &name)?;
            Ok(Program { name, term: jstree::kq_term(&tree)?, p1: None, want: Some(format!("{}\n", line.replace("\\n", "\n"))) })
        })
        .collect()
}

/// The AWFY Lua benchmarks `names` (bench/awfy), one iteration each, against their expected output
/// files. cd's inner count is its aircraft count, whose smallest verified size is 10.
fn awfy(names: &[&str]) -> Result<Vec<Program>, String> {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/bench/awfy");
    names
        .iter()
        .map(|name| {
            let file = format!("{name}.lua");
            let src = std::fs::read(format!("{dir}/{file}")).map_err(|e| e.to_string())?;
            let want = std::fs::read_to_string(format!("{dir}/{name}.expected")).map_err(|e| e.to_string())?;
            let args: &[&str] = if *name == "cd" { &["1", "10", "1"] } else { LUA_ARGS };
            lua_program(&file, &src, want, args)
        })
        .collect()
}

/// The AWFY benchmarks whose P1 residual runs on the CEK and whose mix takes under 20 s: all tiers.
fn awfy_p1() -> Result<Vec<Program>, String> {
    awfy(&["bounce", "list", "mandelbrot", "nbody", "permute", "queens", "richards", "sieve", "storage", "towers"])
}

/// The AWFY benchmarks whose P1 mix takes over 20 s (or whose residual is not run): cek and bc.
fn awfy_slow() -> Result<Vec<Program>, String> {
    awfy(&["cd", "deltablue", "json"])
}

/// The random corpus: the terms of `qc/kernel/gen.qc`'s 200 programs, which the CEK runs to a list.
fn random() -> Result<Vec<Program>, String> {
    let terms = ql::kernel::run_source(expand(compiled("qc/kernel/gen.qc"))?.as_bytes())?;
    let mut out = Vec::new();
    let mut rest = &terms;
    while let Value::Pair(p) = rest {
        out.push(Program { name: format!("random/{}", out.len()), term: write(&p.0), p1: None, want: None });
        rest = &p.1;
    }
    Ok(out)
}

/// Every corpus, each tier of its row: the cells, in table order. The oracle of a corpus program is
/// its expected output, else the CEK's. Each run of a program on a tier is one job; the jobs share
/// the cores longest first (`lpt`), each on a thread of its own (a run interns its symbols on its
/// thread).
pub fn cells() -> Result<Vec<Cell>, String> {
    let mut corpora = Vec::new();
    for (corpus, load, rows) in CORPORA {
        let programs = load()?;
        let wants: Vec<String> = programs.iter().map(|p| p.want.clone().unwrap_or_else(|| cek(&p.term))).collect();
        let tiers = rows.iter().map(|row| TIERS.iter().find(|(t, _)| t == row).copied().ok_or_else(|| format!("no tier {row}"))).collect::<Result<Vec<_>, _>>()?;
        corpora.push((*corpus, programs, wants, tiers));
    }
    // A job: its corpus, its tier in the corpus's row, its program.
    let jobs: Vec<(usize, usize, usize)> = corpora
        .iter()
        .enumerate()
        .flat_map(|(c, (_, programs, _, tiers))| (0..tiers.len()).flat_map(move |t| (0..programs.len()).map(move |p| (c, t, p))))
        .collect();
    let key = |&(c, t, p): &(usize, usize, usize)| format!("{} {} {}", corpora[c].0, corpora[c].3[t].0, corpora[c].1[p].name);
    let mut times = Times::load(TIMES);
    let order = times.order(&jobs.iter().map(key).collect::<Vec<_>>());
    let next = AtomicUsize::new(0);
    let workers = std::thread::available_parallelism().map_or(1, usize::from);
    // Each job's output and time, by job.
    let ran: Vec<(usize, String, Duration)> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                s.spawn(|| {
                    let mut out = Vec::new();
                    while let Some(&j) = order.get(next.fetch_add(1, Ordering::Relaxed)) {
                        let (c, t, p) = jobs[j];
                        // A fresh thread per run: a run interns its symbols on its thread.
                        let at = Instant::now();
                        let got = std::thread::scope(|run| run.spawn(|| (corpora[c].3[t].1)(&corpora[c].1[p])).join().expect("a run panicked"));
                        out.push((j, got, at.elapsed()));
                    }
                    out
                })
            })
            .collect();
        handles.into_iter().flat_map(|h| h.join().expect("an oracle worker panicked")).collect()
    });
    let mut got = vec![String::new(); jobs.len()];
    for (j, out, took) in ran {
        times.record(&key(&jobs[j]), took);
        got[j] = out;
    }
    times.save();
    let mut cells = Vec::new();
    let mut j = 0;
    for (corpus, programs, wants, tiers) in &corpora {
        for &(tier, _) in tiers {
            let mut cell = Cell { corpus, tier, pass: 0, total: programs.len(), diffs: Vec::new() };
            for (p, want) in programs.iter().zip(wants) {
                if got[j] == *want {
                    cell.pass += 1;
                } else {
                    cell.diffs.push(format!("{}: want {want}, got {}", p.name, got[j]));
                }
                j += 1;
            }
            cells.push(cell);
        }
    }
    Ok(cells)
}

/// The oracle jobs' times, by `corpus tier program`, for the order they run in.
const TIMES: &str = "oracle";

/// The Test262 sample: the JS runner's filter and root, run as `qx test262` (its pass and total).
const TEST262_ROOT: &str = "/home/user/test262";
const TEST262_SAMPLE: &str = "built-ins/Array/prototype/map";

fn test262_sample() -> Result<(usize, usize), String> {
    let qx = std::env::current_exe().map_err(|e| e.to_string())?;
    let out = Command::new(qx).args(["test262", "--root", TEST262_ROOT, "--filter", TEST262_SAMPLE, "--threads", "4"]).output().map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().find(|l| l.starts_with("Test262: ")).ok_or("no Test262 summary")?;
    let counts: Vec<usize> = line.split_whitespace().filter_map(|w| w.parse().ok()).collect();
    match counts[..] {
        [pass, total, ..] => Ok((pass, total)),
        _ => Err(format!("unreadable Test262 summary: {line}")),
    }
}

/// `qx oracle`: one line per cell, `corpus tier pass/total`, and its first three diffs; then the Test262 row.
pub fn command(args: &[String]) -> Result<(), String> {
    if !args.is_empty() {
        return Err("usage: qx oracle".into());
    }
    for c in cells()? {
        println!("{:8} {:6} {:5}/{:<5}", c.corpus, c.tier, c.pass, c.total);
        c.diffs.iter().take(3).for_each(|d| println!("    {d}"));
    }
    let (pass, total) = test262_sample()?;
    println!("{:8} {:6} {pass:5}/{total:<5}  ({TEST262_SAMPLE})", "test262", "js");
    Ok(())
}
