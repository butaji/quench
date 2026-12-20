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

use super::luatree;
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
const KERNEL: &[RustLaw] = &[
    ("corpus", kernel_corpus),
    ("surface", kernel_surface),
    ("meta", kernel_meta),
    ("meta_tower", kernel_meta_tower),
    ("mix_identity", kernel_mix_identity),
    ("mix_power", kernel_mix_power),
    ("mix_p1", kernel_mix_p1),
    ("loc_cap", kernel_loc_cap),
    ("bc_corpus", bc_corpus),
    ("bc_agrees_surface", bc_agrees_surface),
    ("lua_small", kernel_lua_small),
    ("lua_richards", kernel_lua_richards),
    ("lua_richards_bc", kernel_lua_richards_bc),
];

/// The KQ corpus directory among the compiled-in sources, and the evaluator written in KQ.
const CORPUS: &str = "qc/kernel/tests/";
const EVALUATOR: &str = "qc/kernel/eval.qc";
/// The partial evaluator (a surface-QC program) and the surface forms it is expanded with.
const MIX_SRC: &str = "qc/kernel/mix.qc";
const SURFACE: &str = "qc/kernel/surface.qc";

/// The KQ corpus (`qc/kernel/tests`, compiled in): (path, source) in name order.
fn corpus() -> Vec<(&'static str, &'static str)> {
    ql::qc::built::FILES.iter().filter(|(p, _)| p.starts_with(CORPUS)).copied().collect()
}

/// The value a program's first line `; => ` names.
fn expected(text: &str) -> Option<&str> {
    text.lines().next().and_then(|l| l.strip_prefix("; => ")).map(str::trim)
}

/// The compiled-in source of `path`.
fn compiled(path: &str) -> &'static str {
    ql::qc::built::FILES.iter().find(|(p, _)| *p == path).map_or_else(|| panic!("{path} is not compiled in"), |(_, s)| s)
}

/// The value the Rust kernel shows for `program`, a KQ expression, run as `(let ((run EVALUATOR))
/// (run (quote PROGRAM) () identity))`: the evaluator is itself a KQ expression, so this runs it
/// on the Rust kernel.
fn meta_run(program: &str) -> String {
    let src = format!("(let ((run {}\n)) (run (quote {program}\n) (quote ()) (fn (v) v)))", compiled(EVALUATOR));
    ql::kernel::run_source(src.as_bytes()).map_or_else(|e| format!("error: {e}"), |v| ql::kernel::show(&v))
}

/// The value the Rust kernel shows for `program`, a KQ expression.
fn direct(program: &str) -> String {
    ql::kernel::run_source(program.as_bytes()).map_or_else(|e| format!("error: {e}"), |v| ql::kernel::show(&v))
}

/// Each corpus program, run by `run`, shows its first line's `; => ` value.
fn check_corpus(run: fn(&str) -> String) {
    let mut failed = Vec::new();
    let programs = corpus();
    for (path, text) in &programs {
        let Some(want) = expected(text) else {
            failed.push(format!("{path}: no `; => ` first line"));
            continue;
        };
        let got = run(text);
        if got != want {
            failed.push(format!("{path}: want {want}, got {got}"));
        }
    }
    assert!(programs.len() >= 25, "the KQ corpus has {} programs, at least 25 expected", programs.len());
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

/// The KQ corpus (`qc/kernel/tests`, compiled in) on the Rust kernel.
fn kernel_corpus() {
    check_corpus(direct);
}

/// The KQ corpus run as bytecode (`src/kernel/bc`, `bcvm`).
fn bc_corpus() {
    check_corpus(bytecode);
}

/// The value the bytecode path shows for `program`, a KQ expression.
fn bytecode(program: &str) -> String {
    ql::kernel::run_bc_source(program.as_bytes()).map_or_else(|e| format!("error: {e}"), |v| ql::kernel::show(&v))
}

/// The KQ corpus run by the KQ evaluator in `qc/kernel/eval.qc` on the Rust kernel.
fn kernel_meta() {
    check_corpus(meta_run);
}

/// The evaluator running the evaluator: `EVALUATOR` runs a program that is itself `EVALUATOR`
/// running the test program. Each shows the value the Rust kernel shows for the test program alone.
fn kernel_meta_tower() {
    const TOWER: &[(&str, &str)] = &[
        ("(let ((fact (fn (n) (if (%lt n 2) 1 (%mul n (fact (%sub n 1))))))) (fact 5))", "120"),
        ("(let ((make (fn (n) (fn (m) (%add n m)))) (add5 (make 5))) (add5 10))", "15"),
        ("(reset (%add 1 (shift k (%add (k 10) (k 20)))))", "32"),
    ];
    let evaluator = compiled(EVALUATOR);
    let mut failed = Vec::new();
    for (program, want) in TOWER {
        let inner = format!("(let ((run2 {evaluator}\n)) (run2 (quote {program}\n) (quote ()) (fn (v) v)))");
        let tower = meta_run(&inner);
        let alone = direct(program);
        if alone != *want || tower != *want {
            failed.push(format!("{program}: want {want}, direct {alone}, tower {tower}"));
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

/// The QC surface forms (`qc/kernel/surface.qc`, compiled in): each program of `qc/kernel/surface-tests`
/// is expanded to a KQ term by `expand` on the kernel, run in the kernel, and its printed value is its first line's.
fn kernel_surface() {
    check_surface(ql::kernel::run_source);
}

/// The surface corpus with each expanded term run as bytecode instead.
fn bc_agrees_surface() {
    check_surface(ql::kernel::run_bc_source);
}

/// Each surface program's printed value, its term run by `run`, is its first line's.
fn check_surface(run: fn(&[u8]) -> Result<ql::kernel::Value, String>) {
    const PREFIX: &str = "qc/kernel/surface-tests/";
    let surface = compiled("qc/kernel/surface.qc");
    let tests: Vec<_> = ql::qc::built::FILES.iter().filter(|(p, _)| p.starts_with(PREFIX)).collect();
    assert!(tests.len() >= 20, "the surface corpus has {} programs, at least 20 expected", tests.len());
    let mut failed = Vec::new();
    for (path, text) in &tests {
        let Some(want) = expected(text) else {
            failed.push(format!("{path}: no `; => ` first line"));
            continue;
        };
        let got = surface_value(surface, text, run).unwrap_or_else(|e| format!("error: {e}"));
        if got != want {
            failed.push(format!("{path}: want {want}, got {got}"));
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

/// The printed value of the surface program `text`: `expand` (`surface`, a KQ expression) turns the
/// quoted program into a KQ term on the kernel, which `run` then evaluates.
fn surface_value(surface: &str, text: &str, run: fn(&[u8]) -> Result<ql::kernel::Value, String>) -> Result<String, String> {
    let expansion = format!("(let ((expand {surface})) (expand (quote ({text}))))");
    let term = ql::kernel::show(&ql::kernel::run_source(expansion.as_bytes())?);
    Ok(ql::kernel::show(&run(term.as_bytes())?))
}

/// The Lua chunk `src`, run on the kernel by `qc/kernel/lua.qc` (compiled in) with the arguments 1 1 1:
/// the text it printed, or the error pair the kernel shows.
fn lua_output(src: &[u8], name: &str, run: fn(&[u8]) -> Result<ql::kernel::Value, String>) -> String {
    let tree = luatree::kq_tree(src, name).unwrap_or_else(|e| panic!("{name}: {e}"));
    let program = format!("{}\n(lua-run (quote {tree}) (quote (1 1 1)))", compiled("qc/kernel/lua.qc"));
    surface_value(compiled("qc/kernel/surface.qc"), &program, run).unwrap_or_else(|e| format!("error: {e}"))
}

/// Each Lua program of `qc/kernel/lua-tests` prints what its first line `-- => ` says: its printed
/// lines separated by `\n` (written as an escape), tabs as `\t`, and a final newline.
fn kernel_lua_small() {
    const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/qc/kernel/lua-tests");
    let mut paths: Vec<PathBuf> = std::fs::read_dir(DIR).expect("qc/kernel/lua-tests").map(|e| e.expect("entry").path()).collect();
    paths.sort();
    assert!(paths.len() >= 10, "the Lua corpus has {} programs, at least 10 expected", paths.len());
    let mut failed = Vec::new();
    for path in &paths {
        let src = std::fs::read(path).expect("a Lua test");
        let name = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let first = String::from_utf8_lossy(&src).lines().next().unwrap_or_default().to_owned();
        let Some(want) = first.strip_prefix("-- => ") else {
            failed.push(format!("{name}: no `-- => ` first line"));
            continue;
        };
        let want = format!("{}\n", want.replace("\\n", "\n").replace("\\t", "\t"));
        let got = lua_output(&src, &name, ql::kernel::run_source);
        if got != want {
            failed.push(format!("{name}: want {want:?}, got {got:?}"));
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

/// AWFY Richards (bench/awfy/richards.lua) on the kernel, one iteration, printing its expected output.
fn kernel_lua_richards() {
    const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/bench/awfy");
    let src = std::fs::read(format!("{DIR}/richards.lua")).expect("richards.lua");
    let want = std::fs::read_to_string(format!("{DIR}/richards.expected")).expect("richards.expected");
    let got = lua_output(&src, "richards.lua", ql::kernel::run_source);
    assert!(got == want, "richards: got {got:?}, want {want:?}");
}

/// AWFY Richards as above, run by the bytecode projection (`ql::kernel::run_bc_source`).
fn kernel_lua_richards_bc() {
    const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/bench/awfy");
    let src = std::fs::read(format!("{DIR}/richards.lua")).expect("richards.lua");
    let want = std::fs::read_to_string(format!("{DIR}/richards.expected")).expect("richards.expected");
    let got = lua_output(&src, "richards.lua", ql::kernel::run_bc_source);
    assert!(got == want, "richards (bytecode): got {got:?}, want {want:?}");
}

/// The partial evaluator `qc/kernel/mix.qc` (a surface-QC program), expanded to KQ and run on the
/// Rust kernel: `mix` of `program` under `division` (a KQ list of (name value) pairs; names not
/// listed are dynamic) is the residual term, returned as its value.
fn mix_residual(program: &str, division: &str) -> Result<ql::kernel::Value, String> {
    let expansion = format!("(let ((expand {}\n)) (expand (quote ({}\n))))", compiled(SURFACE), compiled(MIX_SRC));
    let mix = ql::kernel::show(&ql::kernel::run_source(expansion.as_bytes())?);
    let call = format!("(let ((mix {mix}\n)) (mix (quote {program}\n) (quote {division})))");
    ql::kernel::run_source(call.as_bytes())
}

/// The value of a residual term run with `bindings` (a KQ let list) around it.
fn run_residual(residual: &ql::kernel::Value, bindings: &str) -> String {
    let src = format!("(let ({bindings}) {})", ql::kernel::show(residual));
    ql::kernel::run_source(src.as_bytes()).map_or_else(|e| format!("error: {e}"), |v| ql::kernel::show(&v))
}

/// The surface-QC partial evaluator's mix of `program` under `division`, run with no inputs.
fn mix_run(program: &str) -> String {
    mix_residual(program, "()").map_or_else(|e| format!("error: {e}"), |r| run_residual(&r, ""))
}

/// Mix with nothing static, then the residual run: each corpus program shows its `; =>` value.
fn kernel_mix_identity() {
    check_corpus(mix_run);
}

/// The elements of a proper list.
fn items(v: &ql::kernel::Value) -> Vec<ql::kernel::Value> {
    let mut out = Vec::new();
    let mut rest = v;
    while let ql::kernel::Value::Pair(p) = rest {
        out.push(p.0.clone());
        rest = &p.1;
    }
    out
}

/// The forms of a residual term that are not plain data, applications, or `if`: each call head and
/// each `if` found in it (`quote` data is skipped; let binders are names, not calls).
fn residual_faults(v: &ql::kernel::Value, out: &mut Vec<String>) {
    let ql::kernel::Value::Pair(_) = v else { return };
    let parts = items(v);
    match parts.first().map(ql::kernel::show).as_deref() {
        Some("quote") => {}
        Some("let") => {
            for b in items(&parts[1]) {
                residual_faults(&items(&b)[1], out);
            }
            parts[2..].iter().for_each(|x| residual_faults(x, out));
        }
        Some("fn") => parts[2..].iter().for_each(|x| residual_faults(x, out)),
        Some("if") => {
            out.push("if".into());
            parts[1..].iter().for_each(|x| residual_faults(x, out));
        }
        Some(h) if h.starts_with('%') || matches!(h, "reset" | "shift") => parts[1..].iter().for_each(|x| residual_faults(x, out)),
        Some(h) => {
            out.push(format!("call {h}"));
            parts[1..].iter().for_each(|x| residual_faults(x, out));
        }
        None => parts.iter().for_each(|x| residual_faults(x, out)),
    }
}

/// `(power x n)` with n = 5 static: the residual is multiplications of x only (no call, no `if`),
/// and it runs to 3^5 for x = 3.
fn kernel_mix_power() {
    const POWER: &str = "(let ((power (fn (x n) (if (%eq n 0) 1 (%mul x (power x (%sub n 1))))))) (power x n))";
    let residual = mix_residual(POWER, "((n 5))").unwrap_or_else(|e| panic!("mix failed: {e}"));
    let mut faults = Vec::new();
    residual_faults(&residual, &mut faults);
    assert!(faults.is_empty(), "the residual of power has {faults:?}: {}", ql::kernel::show(&residual));
    let got = run_residual(&residual, "(x 3)");
    assert_eq!(got, "243", "power residual at x = 3");
}

/// P1 = mix(eval, program) with x dynamic, for the program `(fn (x) (fact x))`: the residual runs
/// to the direct program's value for x = 5 and x = 10. Whether the residual still dispatches on the
/// interpreter is not part of this law (see qc/kernel/mix.qc).
fn kernel_mix_p1() {
    const FACT: &str = "(let ((fact (fn (n) (if (%lt n 2) 1 (%mul n (fact (%sub n 1))))))) (fn (x) (fact x)))";
    let program = format!(
        "(let ((run {})) (run (quote {FACT}) (quote ()) (fn (c) (c (%cons x (quote ())) (fn (v mk) v) (quote ())))))",
        compiled(EVALUATOR)
    );
    let residual = mix_residual(&program, "()").unwrap_or_else(|e| panic!("mix failed: {e}"));
    for x in [5, 10] {
        let direct_value = direct(&format!("(let ((fact (fn (n) (if (%lt n 2) 1 (%mul n (fact (%sub n 1))))))) (fact {x}))"));
        let got = run_residual(&residual, &format!("(x {x})"));
        assert_eq!(got, direct_value, "P1 residual at x = {x}");
    }
}

/// The new core's line cap: the kernel's Rust sources and its `qc/kernel` programs (subdirectories
/// excluded), counted together, stay within this many lines.
const LOC_CAP: usize = 3500;

/// The kernel's Rust sources, listed explicitly: `src/kernel/*.rs` at the time of the law.
const KERNEL_RS: &[&str] = &[
    include_str!("../../../kernel/machine.rs"),
    include_str!("../../../kernel/mod.rs"),
    include_str!("../../../kernel/ops.rs"),
    include_str!("../../../kernel/tests.rs"),
];

/// Lines of the kernel: its Rust sources and the `qc/kernel/*.qc` programs compiled in.
fn kernel_loc_cap() {
    const DIR: &str = "qc/kernel/";
    let rs: usize = KERNEL_RS.iter().map(|src| src.lines().count()).sum();
    let qc: usize = ql::qc::built::FILES
        .iter()
        .filter(|(p, _)| p.strip_prefix(DIR).is_some_and(|rest| !rest.contains('/')))
        .map(|(_, src)| src.lines().count())
        .sum();
    assert!(rs + qc <= LOC_CAP, "the kernel is {} lines ({rs} Rust, {qc} QC), the cap is {LOC_CAP}", rs + qc);
}
