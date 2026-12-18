//! Callgrind runs: the instructions a program executes (Ir), whole or by function. Ir is exact and
//! repeatable, so a small run answers what a timing needs many seconds for.

use std::collections::HashMap;
use std::path::Path;
use std::process::{Command, Stdio};

/// Valgrind's report of the total, on stderr.
const COLLECTED: &str = "Collected : ";

fn callgrind(program: &Path, args: &[String], out: &str, extra: &[&str]) -> Result<u64, String> {
    let run = Command::new("valgrind")
        .args(["--tool=callgrind", &format!("--callgrind-out-file={out}")])
        .args(extra)
        .arg(program)
        .args(args)
        .stdout(Stdio::null())
        .output()
        .map_err(|e| format!("valgrind: {e}"))?;
    let err = String::from_utf8_lossy(&run.stderr);
    err.lines()
        .find_map(|l| l.split(COLLECTED).nth(1)?.trim().parse().ok())
        .ok_or_else(|| format!("{} did not run under valgrind:\n{}", program.display(), err.lines().last().unwrap_or("")))
}

/// The instructions `program args` executes.
pub fn ir(program: &Path, args: &[String]) -> Result<u64, String> {
    callgrind(program, args, "/dev/null", &[])
}

/// Ir of each function (self cost, recursion suffix removed) of `program args`, with the total.
pub fn by_function(program: &Path, args: &[String], scratch: &Path) -> Result<(u64, HashMap<String, u64>), String> {
    let out = scratch.to_string_lossy().into_owned();
    let total = callgrind(program, args, &out, &["--compress-strings=no", "--compress-pos=no"])?;
    let text = std::fs::read_to_string(scratch).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(scratch);
    Ok((total, self_costs(&text)))
}

/// The self cost of each function in callgrind's uncompressed output: a cost line after `calls=`
/// is the callee's inclusive cost, not the function's own.
fn self_costs(text: &str) -> HashMap<String, u64> {
    let mut costs = HashMap::new();
    let (mut current, mut skip) = (String::new(), false);
    for line in text.lines() {
        if let Some(name) = line.strip_prefix("fn=") {
            current = name.split('\'').next().unwrap_or(name).to_string();
        } else if line.starts_with("calls=") {
            skip = true;
        } else if line.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '+' | '-' | '*')) {
            let cost = line.split_whitespace().nth(1).and_then(|c| c.parse::<u64>().ok());
            match (std::mem::take(&mut skip), cost) {
                (false, Some(c)) => *costs.entry(current.clone()).or_insert(0) += c,
                _ => {}
            }
        }
    }
    costs
}

/// Runs `jobs` (program, args) on all cores: each one's Ir, in order.
pub fn ir_all(jobs: &[(std::path::PathBuf, Vec<String>)]) -> Result<Vec<u64>, String> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let results = std::sync::Mutex::new(vec![None; jobs.len()]);
    let workers = std::thread::available_parallelism().map_or(1, usize::from);
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some((p, a)) = jobs.get(i) else { break };
                    results.lock().expect("a worker panicked")[i] = Some(ir(p, a));
                }
            });
        }
    });
    results.into_inner().expect("a worker panicked").into_iter().map(|r| r.expect("every job ran")).collect()
}
