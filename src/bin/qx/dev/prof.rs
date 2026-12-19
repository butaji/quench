//! `qx prof FILE.lua [args]`: which primitives a program is made of, and which functions run them.
//! The counting build (cargo feature `prof`, `vm/prof.rs`) gives the dynamic count of each op, of
//! each pair of ops executed one after the other and of the ops each function ran; callgrind on the engine beside `qx` gives the Ir each op's handler
//! spends, so Ir per execution reads off it. The counts come from the dev-fast counting build
//! (no rebuild when nothing changed), the Ir from the optimized engine as it is.

use std::collections::HashMap;
use std::process::{Command, Stdio};

use super::build::{self, ENGINE, cargo, engine_in, target_of_self};
use super::valgrind::by_function;

/// The profile and target directory of the counting build, beside the main target directory.
const COUNTING_PROFILE: &str = "dev-fast";
const COUNTING_DIR: &str = "prof";
/// Pairs shown, and functions.
const TOP_PAIRS: usize = 20;
const TOP_FUNCTIONS: usize = 30;
/// A handler function is `...::h_OP`.
const HANDLER: &str = "::h_";

/// What the counting engine reported: op pair counts and ops per function.
#[derive(Default)]
struct Counts {
    pairs: HashMap<(String, String), u64>,
    functions: Vec<(u64, String)>,
}

/// The counts from the counting engine's stderr, and the program's own stderr lines.
fn counts(stderr: &str) -> (Counts, Vec<String>) {
    let (mut c, mut rest) = (Counts::default(), Vec::new());
    for line in stderr.lines() {
        let Some(body) = line.strip_prefix(ql::vm::PROF_TAG).map(str::trim) else {
            rest.push(line.to_string());
            continue;
        };
        match body.split_whitespace().collect::<Vec<_>>().as_slice() {
            ["pair", a, b, n] => _ = c.pairs.insert((a.to_string(), b.to_string()), n.parse().unwrap_or(0)),
            // A function's name may hold spaces ("main chunk"): the count is the last word.
            ["fn", ..] => match body.strip_prefix("fn ").and_then(|r| r.rsplit_once(' ')) {
                Some((f, n)) => c.functions.push((n.parse().unwrap_or(0), f.to_string())),
                None => rest.push(line.to_string()),
            },
            _ => rest.push(line.to_string()),
        }
    }
    (c, rest)
}

/// Ir spent in each op's handler (self cost), by op name.
fn handler_ir(functions: &HashMap<String, u64>) -> HashMap<String, u64> {
    let mut ir = HashMap::new();
    for (f, &c) in functions {
        if let Some(op) = f.split(HANDLER).nth(1).map(|o| o.split(|ch: char| !ch.is_alphanumeric()).next().unwrap_or("")) {
            *ir.entry(op.to_string()).or_insert(0) += c;
        }
    }
    ir
}

pub fn command(args: &[String]) -> Result<(), String> {
    if args.is_empty() {
        return Err("usage: qx prof FILE.lua [args]".into());
    }
    let (target, _) = target_of_self()?;
    let dir = target.join(COUNTING_DIR);
    build::run(cargo(COUNTING_PROFILE, &dir, &["prof"], false))?;
    let counting = Command::new(engine_in(&dir, COUNTING_PROFILE)?).args(args).stdout(Stdio::null()).output().map_err(|e| e.to_string())?;
    let (counted, noise) = counts(&String::from_utf8_lossy(&counting.stderr));
    noise.iter().for_each(|l| eprintln!("{l}"));
    let engine = std::env::current_exe().map_err(|e| e.to_string())?.with_file_name(ENGINE);
    let scratch = std::env::temp_dir().join(format!("qx-prof-{}.out", std::process::id()));
    let (total, functions) = by_function(&engine, args, &scratch)?;
    show(&counted.pairs, &handler_ir(&functions), total);
    show_functions(counted.functions);
    Ok(())
}

fn show(pairs: &HashMap<(String, String), u64>, ir: &HashMap<String, u64>, total: u64) {
    let mut ops: HashMap<&str, u64> = HashMap::new();
    pairs.iter().for_each(|((_, op), &n)| *ops.entry(op).or_insert(0) += n);
    let dispatched: u64 = ops.values().sum();
    let mut rows: Vec<_> = ops.iter().collect();
    rows.sort_by_key(|(op, n)| (std::cmp::Reverse(**n), **op));
    println!("{:<10} {:>12} {:>6} {:>12} {:>8}", "op", "count", "%", "handler Ir", "Ir/exec");
    for (op, &n) in rows {
        let spent = ir.get(*op).copied().unwrap_or(0);
        println!("{op:<10} {n:>12} {:>5.1}% {spent:>12} {:>8.1}", pct(n, dispatched), spent as f64 / n as f64);
    }
    let handlers: u64 = ir.values().sum();
    println!("{dispatched} dispatches; handlers {handlers} of {total} Ir ({:.1}%), the rest runtime and startup\n", pct(handlers, total));
    let mut pairs: Vec<_> = pairs.iter().collect();
    pairs.sort_by_key(|((a, b), n)| (std::cmp::Reverse(**n), a.clone(), b.clone()));
    println!("{:<22} {:>12} {:>6}", "pair", "count", "%");
    for ((a, b), &n) in pairs.into_iter().take(TOP_PAIRS) {
        println!("{:<22} {n:>12} {:>5.1}%", format!("{a} {b}"), pct(n, dispatched));
    }
}

/// The functions that ran the most ops.
fn show_functions(mut functions: Vec<(u64, String)>) {
    let all: u64 = functions.iter().map(|(n, _)| n).sum();
    functions.sort_by(|a, b| b.cmp(a));
    println!("\n{:<40} {:>12} {:>6}", "function", "ops", "%");
    for (n, f) in functions.into_iter().take(TOP_FUNCTIONS) {
        println!("{f:<40} {n:>12} {:>5.1}%", pct(n, all));
    }
}

fn pct(part: u64, whole: u64) -> f64 {
    100.0 * part as f64 / whole.max(1) as f64
}
