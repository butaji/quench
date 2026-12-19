//! `qx laws [FILTER]`: the laws as executable checks, each run in its own process (a failed
//! assertion aborts under the release profile) and all at once on the available cores. A law is
//! either a Rust function written once with `laws!` (also a `cargo test`) or a Lua program of
//! `tests/lua` whose output must be its `.expected` file's.

use std::collections::BTreeSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use crate::op::NAMES;
use crate::proto::Proto;
use crate::qc::algebra::sources;
use crate::qc::mix::{BLOCK, MIX, PRELUDE};

use super::opcost::OpCosts;
use super::session::{Session, root};

/// Wraps the law functions of a module (each marked `#[law]`; other items pass through): they
/// stay ordinary public functions, `LAWS` lists them for `qx laws`, and under `cargo test` each is
/// also a test, so a law has one body.
macro_rules! laws {
    (@collect [$($done:ident)*]) => {
        /// The module's laws by name.
        pub const LAWS: &[(&str, fn())] = &[$((stringify!($done), $done)),*];
        #[cfg(test)]
        mod as_tests {
            $(#[test] fn $done() { super::$done() })*
        }
    };
    (@collect [$($done:ident)*] $(#[doc = $d:literal])* #[law] fn $name:ident() $body:block $($rest:tt)*) => {
        $(#[doc = $d])* pub fn $name() $body
        $crate::dev::laws::laws!(@collect [$($done)* $name] $($rest)*);
    };
    (@collect [$($done:ident)*] $item:item $($rest:tt)*) => {
        $item
        $crate::dev::laws::laws!(@collect [$($done)*] $($rest)*);
    };
    ($($all:tt)*) => { $crate::dev::laws::laws!(@collect [] $($all)*); };
}
pub(crate) use laws;

/// A Rust law: its name and function.
pub type RustLaw = (&'static str, fn());

/// The law modules, by the prefix their laws are named with.
const MODULES: &[(&str, &[RustLaw])] = &[
    ("mix", crate::qc::mix::tests::LAWS),
    ("algebra", crate::qc::algebra::tests::LAWS),
    ("state", crate::qc::algebra::state_tests::LAWS),
    ("axioms", crate::qc::algebra::axiom_tests::LAWS),
];

/// Where the Lua conformance programs and their expected output are, under the crate root.
const LUA_DIR: &str = "tests/lua";
/// qc-interp, the subject program the mix laws run, beside the mix sources.
const INTERP: &str = "qc/qc-interp.qc";
/// `qx laws --affected BLOCK...`: only the laws that depend on these Blocks.
const AFFECTED: &str = "--affected";
const LUA_PREFIX: &str = "lua";
/// The subcommand that runs one Rust law in this process.
pub const ONE: &str = "law";

enum Law {
    Rust(String),
    Lua(PathBuf),
}

fn all() -> Vec<(String, Law)> {
    let mut laws: Vec<(String, Law)> = MODULES
        .iter()
        .flat_map(|(m, ls)| ls.iter().map(move |(n, _)| (format!("{m}/{n}"), Law::Rust(format!("{m}/{n}")))))
        .collect();
    let mut programs: Vec<PathBuf> = std::fs::read_dir(root().join(LUA_DIR))
        .into_iter()
        .flatten()
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "lua"))
        .collect();
    programs.sort();
    for p in programs {
        let stem = p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        laws.push((format!("{LUA_PREFIX}/{stem}"), Law::Lua(p)));
    }
    laws
}

/// `qx law NAME`: runs one Rust law here (what `qx laws` spawns).
pub fn one(args: &[String]) -> Result<(), String> {
    let name = args.first().ok_or("usage: qx law MODULE/NAME")?;
    let law = MODULES.iter().flat_map(|(m, ls)| ls.iter().map(move |(n, f)| (format!("{m}/{n}"), f))).find(|(n, _)| n == name);
    law.map(|(_, f)| f()).ok_or_else(|| format!("no law {name}"))
}

/// Runs `cmd` with stdout and stderr in one pipe, in order: its success and everything it wrote.
fn capture(mut cmd: Command) -> Result<(bool, String), String> {
    let (mut reader, writer) = std::io::pipe().map_err(|e| e.to_string())?;
    cmd.stdout(writer.try_clone().map_err(|e| e.to_string())?).stderr(writer);
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    drop(cmd);
    let mut out = Vec::new();
    reader.read_to_end(&mut out).map_err(|e| e.to_string())?;
    let status = child.wait().map_err(|e| e.to_string())?;
    Ok((status.success(), String::from_utf8_lossy(&out).into_owned()))
}

/// The command a law runs as: a Rust law by `qx law`; a Lua program by `qx run`, or by `binary`
/// (a built runtime) when given.
fn command_for(law: &Law, binary: Option<&Path>) -> Result<Command, String> {
    let qx = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut cmd = Command::new(binary.filter(|_| matches!(law, Law::Lua(_))).unwrap_or(&qx));
    match (law, binary) {
        (Law::Rust(name), _) => cmd.args([ONE, name]),
        (Law::Lua(path), via) => {
            if via.is_none() {
                cmd.arg("run");
            }
            cmd.arg(path.file_name().unwrap_or_default()).current_dir(path.parent().unwrap_or(&root().join(LUA_DIR)))
        }
    };
    Ok(cmd)
}

/// Whether the law passed, and what to show when it did not.
fn check(law: &Law, binary: Option<&Path>) -> Result<(), String> {
    let cmd = command_for(law, binary)?;
    let (ok, out) = capture(cmd)?;
    match law {
        Law::Rust(_) if ok => Ok(()),
        Law::Rust(_) => Err(out),
        Law::Lua(path) => {
            let want = std::fs::read_to_string(path.with_extension("expected")).map_err(|e| e.to_string())?;
            if out.trim_end() == want.trim_end() { Ok(()) } else { Err(format!("output differs from {}.expected:\n{out}", path.display())) }
        }
    }
}

/// A law's outcome: which of the selected it is, how long it took, and why it failed.
type Outcome = (usize, Duration, Result<(), String>);

/// Runs every selected law on all cores, handing each outcome to `done` as it finishes.
fn run_all(selected: &[(String, Law)], binary: Option<&Path>, mut done: impl FnMut(Outcome)) {
    let next = AtomicUsize::new(0);
    let workers = std::thread::available_parallelism().map_or(1, usize::from);
    let (send, outcomes) = std::sync::mpsc::channel();
    std::thread::scope(|s| {
        for _ in 0..workers {
            let send = send.clone();
            let next = &next;
            s.spawn(move || {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some((_, law)) = selected.get(i) else { break };
                    let t = Instant::now();
                    let r = check(law, binary);
                    // The receiver lives until every worker has finished.
                    let _ = send.send((i, t.elapsed(), r));
                }
            });
        }
        drop(send);
        outcomes.iter().for_each(&mut done);
    });
}

pub fn command(args: &[String]) -> Result<(), String> {
    if let [flag, blocks @ ..] = args && flag == AFFECTED {
        return run_affected(blocks);
    }
    let filter = args.first().map_or("", String::as_str);
    report(all().into_iter().filter(|(n, _)| n.contains(filter)).collect(), None, FAIL_LINES)
}

/// Runs the laws whose names `select` accepts, Lua programs under `binary` (a built runtime),
/// one line per outcome.
pub fn report_matching(select: &dyn Fn(&str) -> bool, binary: &Path) -> Result<(), String> {
    report(all().into_iter().filter(|(n, _)| select(n)).collect(), Some(binary), 0)
}

/// A Block of the op definitions (`qc/ops/*.qc`): an op, a `defblock` or a `defprim`, by name.
pub type BlockId = String;

/// The ops a prototype and its nested ones execute, by name.
fn ops_of(p: &Proto, out: &mut BTreeSet<String>) {
    out.extend(p.code.iter().map(|i| NAMES[usize::from(i.code())].to_string()));
    p.protos.iter().for_each(|c| ops_of(c, out));
}

/// The ops the program of a law runs: a Lua law's compiled program, a Rust law's mix and
/// qc-interp sources (what the mix laws run on the VM).
fn ops_run(s: &mut Session, law: &Law) -> Result<BTreeSet<String>, String> {
    let mut ops = BTreeSet::new();
    let proto = match law {
        Law::Lua(path) => s.compile_lua(&std::fs::read(path).map_err(|e| e.to_string())?, "law")?,
        Law::Rust(_) => {
            let src = sources(&[MIX.concat().as_slice(), &[PRELUDE, BLOCK, INTERP]].concat())?;
            s.compile_qc(src.as_bytes(), "mix")?
        }
    };
    ops_of(&proto, &mut ops);
    Ok(ops)
}

/// Runs the laws that depend on any of `blocks` through the op dependency graph: a law is
/// affected when its program executes an op that is, or is built on, one of them.
pub fn run_affected(blocks: &[BlockId]) -> Result<(), String> {
    let affected = OpCosts::load()?.affected_ops(blocks);
    let mut s = Session::with_disk_lua()?;
    let mut selected = Vec::new();
    for (name, law) in all() {
        if ops_run(&mut s, &law)?.iter().any(|o| affected.contains(o)) {
            selected.push((name, law));
        }
    }
    println!("{} ops affected, {} laws selected", affected.len(), selected.len());
    report(selected, None, FAIL_LINES)
}

/// Runs `selected` (Lua programs under `binary` when given) and prints each outcome as it
/// finishes, one line each with up to `detail` more lines of a failure's output, then a summary.
fn report(selected: Vec<(String, Law)>, binary: Option<&Path>, detail: usize) -> Result<(), String> {
    let start = Instant::now();
    let mut failed = 0;
    run_all(&selected, binary, |(i, took, r)| {
        let (name, ms) = (&selected[i].0, took.as_millis());
        match r {
            Ok(()) => println!("PASS {name} ({ms} ms)"),
            Err(why) => {
                failed += 1;
                let mut lines = why.lines().filter(|l| !l.trim().is_empty());
                println!("FAIL {name} ({ms} ms) {}", lines.next().unwrap_or_default());
                lines.take(detail).for_each(|l| println!("    {l}"));
            }
        }
    });
    println!("passed {}, failed {failed} ({} ms)", selected.len() - failed, start.elapsed().as_millis());
    if failed == 0 { Ok(()) } else { Err(format!("{failed} laws failed")) }
}

/// Lines of a failing law's output `qx laws` shows beyond its first.
const FAIL_LINES: usize = 12;
