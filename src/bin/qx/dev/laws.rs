//! `qx laws [FILTER]`: the laws as executable checks, each run in its own process (a failed
//! assertion aborts under the release profile) and all at once on the available cores.

use std::io::Read;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use super::lpt::Times;
use super::lua_kernel::compiled;

/// A law: its name and function.
pub type RustLaw = (&'static str, fn());

/// The law modules, by the prefix their laws are named with.
const MODULES: &[(&str, &[RustLaw])] = &[("kernel", KERNEL)];

/// The subcommand that runs one law in this process.
pub const ONE: &str = "law";

fn all() -> Vec<String> {
    MODULES.iter().flat_map(|(m, ls)| ls.iter().map(move |(n, _)| format!("{m}/{n}"))).collect()
}

/// `qx law NAME`: runs one law here (what `qx laws` spawns), on a big stack: the kernel programs
/// recurse deeply.
pub fn one(args: &[String]) -> Result<(), String> {
    let name = args.first().ok_or("usage: qx law MODULE/NAME")?;
    let law = MODULES.iter().flat_map(|(m, ls)| ls.iter().map(move |(n, f)| (format!("{m}/{n}"), *f))).find(|(n, _)| n == name);
    let (_, f) = law.ok_or_else(|| format!("no law {name}"))?;
    ql::big_stack().spawn(f).map_err(|e| e.to_string())?.join().unwrap_or_else(|e| std::panic::resume_unwind(e));
    Ok(())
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

/// Whether the law passed, and what to show when it did not.
fn check(name: &str) -> Result<(), String> {
    let mut cmd = Command::new(std::env::current_exe().map_err(|e| e.to_string())?);
    cmd.args([ONE, name]);
    let (ok, out) = capture(cmd)?;
    if ok { Ok(()) } else { Err(out) }
}

/// A law's outcome: which of the selected it is, how long it took, and why it failed.
type Outcome = (usize, Duration, Result<(), String>);

/// Runs every selected law on all cores, longest first (`lpt`), handing each outcome to `done` as it
/// finishes.
fn run_all(selected: &[String], mut done: impl FnMut(Outcome)) {
    let mut times = Times::load(TIMES);
    let order = times.order(selected);
    let next = AtomicUsize::new(0);
    let workers = std::thread::available_parallelism().map_or(1, usize::from);
    let (send, outcomes) = std::sync::mpsc::channel();
    std::thread::scope(|s| {
        for _ in 0..workers {
            let send = send.clone();
            let (next, order) = (&next, &order);
            s.spawn(move || {
                while let Some(&i) = order.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let t = Instant::now();
                    let r = check(&selected[i]);
                    // The receiver lives until every worker has finished.
                    let _ = send.send((i, t.elapsed(), r));
                }
            });
        }
        drop(send);
        outcomes.iter().for_each(|o: Outcome| {
            times.record(&selected[o.0], o.1);
            done(o)
        });
    });
    times.save();
}

/// The laws' times, by name, for the order they run in.
const TIMES: &str = "laws";

pub fn command(args: &[String]) -> Result<(), String> {
    let filter = args.first().map_or("", String::as_str);
    report(all().into_iter().filter(|n| n.contains(filter)).collect())
}

/// Runs `selected` and prints each outcome as it finishes, one line each with up to `FAIL_LINES`
/// more lines of a failure's output, then a summary.
fn report(selected: Vec<String>) -> Result<(), String> {
    let start = Instant::now();
    let mut failed = 0;
    run_all(&selected, |(i, took, r)| {
        let (name, ms) = (&selected[i], took.as_millis());
        match r {
            Ok(()) => println!("PASS {name} ({ms} ms)"),
            Err(why) => {
                failed += 1;
                let mut lines = why.lines().filter(|l| !l.trim().is_empty());
                println!("FAIL {name} ({ms} ms) {}", lines.next().unwrap_or_default());
                lines.take(FAIL_LINES).for_each(|l| println!("    {l}"));
            }
        }
    });
    println!("passed {}, failed {failed} ({} ms)", selected.len() - failed, start.elapsed().as_millis());
    if failed == 0 { Ok(()) } else { Err(format!("{failed} laws failed")) }
}

/// Lines of a failing law's output `qx laws` shows beyond its first.
const FAIL_LINES: usize = 12;

/// The KQ kernel's laws (`src/kernel`), and the oracle: every corpus on every tier (`qx oracle`).
/// The arguments of the Lua laws' chunks: the richards sizes, 1 1 1.
pub(super) const LUA_ARGS: &[&str] = &["1", "1", "1"];

const KERNEL: &[RustLaw] = &[
    ("oracle", kernel_oracle),
    ("meta_tower", kernel_meta_tower),
    ("mix_power", kernel_mix_power),
    ("mix_p1", kernel_mix_p1),
    ("offline_power", kernel_offline_power),
    ("offline_p1", kernel_offline_p1),
    ("offline_p2", kernel_offline_p2),
    ("loc_cap", kernel_loc_cap),
];

const EVALUATOR: &str = "qc/kernel/eval.qc";
/// The partial evaluator (a surface-QC program) and the surface forms it is expanded with.
const MIX_SRC: &str = "qc/kernel/mix.qc";
/// The offline mix (replacing MIX_SRC): the specializer, then the binding-time analysis ending in `mix`.
const OFFLINE_SRC: [&str; 2] = ["qc/kernel/spec.qc", "qc/kernel/bta.qc"];
const SURFACE: &str = "qc/kernel/surface.qc";


/// The value the Rust kernel shows for `program`, a KQ expression, run as `(let ((run EVALUATOR))
/// (run (quote PROGRAM)))`: the evaluator is itself a KQ expression, so this runs it on the Rust kernel.
pub(super) fn meta_run(program: &str) -> String {
    let src = format!("(let ((run {}\n)) (run (quote {program}\n)))", compiled(EVALUATOR));
    ql::kernel::run_bc_source(src.as_bytes()).map_or_else(|e| format!("error: {e}"), |v| ql::kernel::show(&v))
}

/// The value the Rust kernel shows for `program`, a KQ expression.
fn direct(program: &str) -> String {
    ql::kernel::run_source(program.as_bytes()).map_or_else(|e| format!("error: {e}"), |v| ql::kernel::show(&v))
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
        let inner = format!("(let ((run2 {evaluator}\n)) (run2 (quote {program}\n)))");
        let tower = meta_run(&inner);
        let alone = direct(program);
        if alone != *want || tower != *want {
            failed.push(format!("{program}: want {want}, direct {alone}, tower {tower}"));
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

/// The partial evaluator `qc/kernel/mix.qc` (a surface-QC program), expanded to KQ and run on the
/// Rust kernel: `mix` of `program` under `division` (a KQ list of (name value) pairs; names not
/// listed are dynamic) is the residual term, returned as its value.
pub(super) fn mix_residual(program: &str, division: &str) -> Result<ql::kernel::Value, String> {
    residual_by(&[MIX_SRC], program, division)
}

/// The KQ term of the surface sources `files` (concatenated) followed by `tail`, expanded by SURFACE.
fn expanded(files: &[&str], tail: &str) -> Result<String, String> {
    let text: Vec<&str> = files.iter().map(|f| compiled(f)).collect();
    let expansion = format!("(let ((expand {}\n)) (expand (quote ({}\n{tail}\n))))", compiled(SURFACE), text.join("\n"));
    Ok(ql::kernel::write(&ql::kernel::run_bc_source(expansion.as_bytes())?))
}

/// `mix` of the sources `files` (whose expansion is the mix closure) on `program` under `division`.
fn residual_by(files: &[&str], program: &str, division: &str) -> Result<ql::kernel::Value, String> {
    let mix = expanded(files, "")?;
    let call = format!("(let ((mix {mix}\n)) (mix (quote {program}\n) (quote {division})))");
    no_mix_error(ql::kernel::run_bc_source(call.as_bytes())?)
}

/// A mix result, or the message of its `(mix-error msg)`.
fn no_mix_error(v: ql::kernel::Value) -> Result<ql::kernel::Value, String> {
    match &v {
        ql::kernel::Value::Pair(p) if matches!(&p.0, ql::kernel::Value::Sym(s) if &**s == "mix-error") => Err(items(&p.1).first().map_or_else(String::new, ql::kernel::show)),
        _ => Ok(v),
    }
}

/// The value of a residual term run with `bindings` (a KQ let list) around it.
fn run_residual(residual: &ql::kernel::Value, bindings: &str) -> String {
    let src = format!("(let ({bindings}) {})", ql::kernel::write(residual));
    ql::kernel::run_source(src.as_bytes()).map_or_else(|e| format!("error: {e}"), |v| ql::kernel::show(&v))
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

/// Every corpus program on every tier of its row agrees with its oracle (`qx oracle`'s cells, none empty).
fn kernel_oracle() {
    let cells = super::oracle::cells().unwrap_or_else(|e| panic!("oracle: {e}"));
    let bad: Vec<String> = cells.iter().filter(|c| c.pass != c.total || c.total == 0).map(|c| format!("{}/{}: {}/{}", c.corpus, c.tier, c.pass, c.total)).collect();
    assert!(bad.is_empty(), "cells not total: {}", bad.join(", "));
}

/// The evaluator's own names: a P1 residual that mentions one still runs the interpreter.
const EVALUATOR_NAMES: &[&str] = &[
    "ev", "ev-list", "ev-let", "ev-shift", "apply-args", "make-fn", "init-all", "lookup", "extend", "ops", "op-row",
    "len", "fill-at", "index-of", "names-of", "fail",
];

/// P1 = mix(eval, program) with x dynamic, for the program `(fn (x) (fact x))`, the interpreter run on
/// the program. The residual runs to the direct value for x = 5 and x = 10, has no `%kind` and no
/// `(quote fn)` test, no name of the evaluator, and prints in at most three times the program's size.
fn kernel_mix_p1() {
    const FACT: &str = "(let ((fact (fn (n) (if (%lt n 2) 1 (%mul n (fact (%sub n 1))))))) (fn (x) (fact x)))";
    let program = format!("(let ((run {})) ((run (quote {FACT})) x))", compiled(EVALUATOR));
    let residual = mix_residual(&program, "()").unwrap_or_else(|e| panic!("mix failed: {e}"));
    let printed = ql::kernel::show(&residual);
    let tokens: Vec<&str> = printed.split(|c: char| c.is_whitespace() || c == '(' || c == ')').filter(|t| !t.is_empty()).collect();
    let base = |t: &str| t.split('%').next().unwrap_or_default().to_owned();
    assert!(!tokens.contains(&"%kind"), "P1 residual tests a kind: {printed}");
    assert!(!printed.contains("(quote fn)"), "P1 residual compares to fn: {printed}");
    let named: Vec<&&str> = tokens.iter().filter(|t| EVALUATOR_NAMES.contains(&base(t).as_str())).collect();
    assert!(named.is_empty(), "P1 residual has evaluator names {named:?}: {printed}");
    let program_size = direct(&format!("(quote {FACT})")).len();
    assert!(printed.len() <= 3 * program_size, "P1 residual has {} bytes, the program {program_size}: {printed}", printed.len());
    for (x, want) in [(5, "120"), (10, "3628800")] {
        assert_eq!(run_residual(&residual, &format!("(x {x})")), want, "P1 residual at x = {x}");
    }
}

/// `kernel_mix_power` on the offline mix.
fn kernel_offline_power() {
    const POWER: &str = "(let ((power (fn (x n) (if (%eq n 0) 1 (%mul x (power x (%sub n 1))))))) (power x n))";
    let residual = residual_by(&OFFLINE_SRC, POWER, "((n 5))").unwrap_or_else(|e| panic!("mix failed: {e}"));
    let mut faults = Vec::new();
    residual_faults(&residual, &mut faults);
    assert!(faults.is_empty(), "the residual of power has {faults:?}: {}", ql::kernel::show(&residual));
    assert_eq!(run_residual(&residual, "(x 3)"), "243", "power residual at x = 3");
}

const FACT: &str = "(let ((fact (fn (n) (if (%lt n 2) 1 (%mul n (fact (%sub n 1))))))) (fn (x) (fact x)))";
/// The evaluator applied to the program `prog`, a free name: P1 has it static, P2 compiles it.
fn eval_on_prog() -> String {
    format!("(let ((run {})) ((run prog) x))", compiled(EVALUATOR))
}

/// Typed Jones optimality of P1 on the offline mix: mix(eval, fact) is fact itself, one recursive fn of
/// the same shape: no frame, no evaluator name, no closure of an op, no larger than the program.
fn kernel_offline_p1() {
    let residual = residual_by(&OFFLINE_SRC, &eval_on_prog(), &format!("((prog {FACT}))")).unwrap_or_else(|e| panic!("mix failed: {e}"));
    let printed = ql::kernel::show(&residual);
    for bad in ["%alloc", "%load", "%store", "%kind", "(quote fn)"] {
        assert!(!printed.contains(bad), "P1 residual has {bad}: {printed}");
    }
    let tokens: Vec<&str> = printed.split(|c: char| c.is_whitespace() || c == '(' || c == ')').filter(|t| !t.is_empty()).collect();
    assert_eq!(tokens.iter().filter(|t| **t == "fn").count(), 1, "P1 residual has one fn: {printed}");
    let program = FACT.split_whitespace().count();
    assert!(printed.split_whitespace().count() <= program, "P1 residual is larger than the program: {printed}");
    for (x, want) in [(5, "120"), (10, "3628800")] {
        assert_eq!(run_residual(&residual, &format!("(x {x})")), want, "P1 residual at x = {x}");
    }
}

/// P2 on the offline mix: the compiler mix(spec, ann(eval)), made by mix applied to its own specializer,
/// compiles fact to exactly mix(eval, fact).
fn kernel_offline_p2() {
    let spec = expanded(&OFFLINE_SRC[..1], "(spec ann svals)").unwrap_or_else(|e| panic!("expand: {e}"));
    let mix = expanded(&OFFLINE_SRC, "").unwrap_or_else(|e| panic!("expand: {e}"));
    let bta = expanded(&OFFLINE_SRC, "bta").unwrap_or_else(|e| panic!("expand: {e}"));
    let ann = format!("(let ((bta {bta}\n)) (bta (quote {}\n) (quote (prog))))", eval_on_prog());
    let ann = ql::kernel::write(&ql::kernel::run_bc_source(ann.as_bytes()).unwrap_or_else(|e| panic!("bta: {e}")));
    let call = format!("(let ((mix {mix}\n)) (mix (quote {spec}\n) (quote ((ann {ann})))))");
    let compiler = ql::kernel::run_bc_source(call.as_bytes()).unwrap_or_else(|e| panic!("P2: {e}"));
    let compiler = ql::kernel::write(&no_mix_error(compiler).unwrap_or_else(|e| panic!("P2 mix: {e}")));
    let compiled = format!("(let ((svals (quote ((prog {FACT}))))) {compiler})");
    let target = ql::kernel::run_bc_source(compiled.as_bytes()).unwrap_or_else(|e| panic!("compiler: {e}"));
    let p1 = residual_by(&OFFLINE_SRC, &eval_on_prog(), &format!("((prog {FACT}))")).unwrap_or_else(|e| panic!("P1: {e}"));
    assert_eq!(ql::kernel::write(&target), ql::kernel::write(&p1), "the P2 compiler's target differs from P1");
}

/// The new core's line cap: the kernel's Rust sources and its `qc/kernel` programs (subdirectories
/// excluded), counted together, stay within this many lines. Grammars are not counted (user 12-21).
const LOC_CAP: usize = 3500;

/// The front ends' grammars in `qc/kernel`: the shared core and each language's lexical and phrase grammar.
const GRAMMARS: &[&str] = &["syntax.qc", "lua-syntax.qc", "js-lex.qc", "js-syntax.qc"];

/// The kernel's Rust sources, listed explicitly: `src/kernel/*.rs` at the time of the law.
const KERNEL_RS: &[&str] = &[
    include_str!("../../../kernel/bc.rs"),
    include_str!("../../../kernel/bcvm.rs"),
    include_str!("../../../kernel/mem.rs"),
    include_str!("../../../kernel/mod.rs"),
    include_str!("../../../kernel/ops.rs"),
];

/// Lines of the kernel: its Rust sources and the `qc/kernel/*.qc` programs compiled in.
fn kernel_loc_cap() {
    const DIR: &str = "qc/kernel/";
    let rs: usize = KERNEL_RS.iter().map(|src| src.lines().count()).sum();
    let qc: usize = super::source::built_files()
        .iter()
        .filter(|(p, _)| p.strip_prefix(DIR).is_some_and(|rest| !rest.contains('/') && !GRAMMARS.contains(&rest)))
        .map(|(_, src)| src.lines().count())
        .sum();
    assert!(rs + qc <= LOC_CAP, "the kernel is {} lines ({rs} Rust, {qc} QC), the cap is {LOC_CAP}", rs + qc);
}
