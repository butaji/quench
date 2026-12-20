//! `qx laws [FILTER]`: the laws as executable checks, each run in its own process (a failed
//! assertion aborts under the release profile) and all at once on the available cores. A law is
//! either a Rust function written once with `ql::laws!` (also a `cargo test`) or a Lua program of
//! `tests/lua` whose output must be its `.expected` file's.

use std::collections::BTreeSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use ql::op::NAMES;
use ql::proto::Proto;
use ql::qc::mix::{BLOCK, MIX, project::QC_INTERP};

use super::session::Session;
use ql::qc::mix::lua_tests::corpus_programs;

/// A Rust law: its name and function.
pub type RustLaw = (&'static str, fn());

/// The law modules, by the prefix their laws are named with.
const MODULES: &[(&str, &[RustLaw])] = &[
    ("mix", ql::qc::mix::tests::LAWS),
    ("jones", ql::qc::mix::lua_cost::LAWS),
    ("kernel-infer", ql::kernel::tests::LAWS),
    ("algebra", ql::qc::algebra::tests::LAWS),
    ("state", ql::qc::algebra::state_tests::LAWS),
    ("axioms", ql::qc::algebra::axiom_tests::LAWS),
    ("par", ql::qc::par::tests::LAWS),
    ("lua-mix", ql::qc::mix::lua_tests::LAWS),
    ("differential", ql::qc::mix::differential::LAWS),
    ("emit", ql::qc::emit_tests::LAWS),
    ("jones", ql::qc::mix::jones::LAWS),
    ("kernel", KERNEL),
];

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
    for p in corpus_programs().unwrap_or_default() {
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
            cmd.arg(path.file_name().unwrap_or_default()).current_dir(path.parent().expect("script in the Lua corpus"))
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
            s.compile_sources(&[MIX.concat().as_slice(), &[BLOCK], QC_INTERP.source].concat(), "mix")?
        }
    };
    ops_of(&proto, &mut ops);
    Ok(ops)
}

/// Runs the laws that depend on any of `blocks` through the op dependency graph: a law is
/// affected when its program executes an op that is, or is built on, one of them.
pub fn run_affected(blocks: &[BlockId]) -> Result<(), String> {
    let affected = ql::qc::algebra::Algebras::load()?.affected_ops(blocks)?;
    let mut s = Session::with_built_lua()?;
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

/// The KQ kernel's laws (`src/kernel`).
const KERNEL: &[RustLaw] = &[("corpus", kernel_corpus), ("surface", kernel_surface)];

/// The KQ corpus (`qc/kernel/tests`, compiled in): each program's printed value is its first line's
/// `; => ` value.
fn kernel_corpus() {
    const PREFIX: &str = "qc/kernel/tests/";
    let mut failed = Vec::new();
    let programs: Vec<_> = ql::qc::built::FILES.iter().filter(|(p, _)| p.starts_with(PREFIX)).collect();
    for (path, text) in &programs {
        let Some(want) = text.lines().next().and_then(|l| l.strip_prefix("; => ")).map(str::trim) else {
            failed.push(format!("{path}: no `; => ` first line"));
            continue;
        };
        let got = ql::kernel::run_source(text.as_bytes()).map_or_else(|e| format!("error: {e}"), |v| ql::kernel::show(&v));
        if got != want {
            failed.push(format!("{path}: want {want}, got {got}"));
        }
    }
    assert!(programs.len() >= 25, "the KQ corpus has {} programs, at least 25 expected", programs.len());
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

/// The QC surface forms (`qc/kernel/surface.qc`, compiled in): each program of `qc/kernel/surface-tests`
/// is expanded to a KQ term by `expand`, run in the kernel, and its printed value is its first line's.
fn kernel_surface() {
    const SURFACE: &str = "qc/kernel/surface.qc";
    const PREFIX: &str = "qc/kernel/surface-tests/";
    let files = &ql::qc::built::FILES;
    let (_, surface) = files.iter().find(|(p, _)| *p == SURFACE).expect("qc/kernel/surface.qc is compiled in");
    let tests: Vec<_> = files.iter().filter(|(p, _)| p.starts_with(PREFIX)).collect();
    assert!(tests.len() >= 20, "the surface corpus has {} programs, at least 20 expected", tests.len());
    let mut failed = Vec::new();
    for (path, text) in &tests {
        let Some(want) = text.lines().next().and_then(|l| l.strip_prefix("; => ")).map(str::trim) else {
            failed.push(format!("{path}: no `; => ` first line"));
            continue;
        };
        let got = surface_value(surface, text).unwrap_or_else(|e| format!("error: {e}"));
        if got != want {
            failed.push(format!("{path}: want {want}, got {got}"));
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

/// The printed value of the surface program `text`: `expand` (`surface`, a KQ expression) turns the
/// quoted program into a KQ term, which the kernel then evaluates.
fn surface_value(surface: &str, text: &str) -> Result<String, String> {
    let expansion = format!("(let ((expand {surface})) (expand (quote ({text}))))");
    let term = ql::kernel::show(&ql::kernel::run_source(expansion.as_bytes())?);
    Ok(ql::kernel::show(&ql::kernel::run_source(term.as_bytes())?))
}
