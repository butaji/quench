//! The Lua edge on the kernel: a chunk's tree (`luatree`, the parse), its program (`lua.qc` and
//! `surface.qc`, the expansion) and the run. `qx kq-lua FILE.lua [ARGS...]` runs a chunk as bytecode
//! and prints its output; the laws run the same path with the kernel or the bytecode VM.

use std::time::{Duration, Instant};

use ql::kernel::{Value, show};

use super::luatree;

/// The compiled-in source of `path`.
pub fn compiled(path: &str) -> &'static str {
    ql::qc::built::FILES.iter().find(|(p, _)| *p == path).map_or_else(|| panic!("{path} is not compiled in"), |(_, s)| s)
}

/// The printed value of the surface program `text`: `expand` (`surface`, a KQ expression) turns the
/// quoted program into a KQ term on the kernel, which `run` then evaluates.
pub fn surface_value(surface: &str, text: &str, run: fn(&[u8]) -> Result<Value, String>) -> Result<String, String> {
    let expansion = format!("(let ((expand {surface})) (expand (quote ({text}))))");
    let term = show(&ql::kernel::run_source(expansion.as_bytes())?);
    Ok(show(&run(term.as_bytes())?))
}

/// The KQ term of the Lua chunk whose tree is `tree`, run with the arguments `args` as its `arg`
/// table: `lua.qc`'s definitions and the call, expanded by `surface.qc`. An argument is read as a KQ
/// datum, so a number is an int and anything else a symbol.
fn kq_term(tree: &str, args: &[&str]) -> Result<String, String> {
    let program = format!("{}\n(lua-run (quote {tree}) (quote ({})))", compiled("qc/kernel/lua.qc"), args.join(" "));
    let expansion = format!("(let ((expand {})) (expand (quote ({program}))))", compiled("qc/kernel/surface.qc"));
    Ok(show(&ql::kernel::run_source(expansion.as_bytes())?))
}

/// The output of the Lua chunk `src` run with `args` by `run`, or `error: MESSAGE` when a stage fails.
pub fn output(src: &[u8], name: &str, args: &[&str], run: fn(&[u8]) -> Result<Value, String>) -> String {
    let tree = luatree::kq_tree(src, name).unwrap_or_else(|e| panic!("{name}: {e}"));
    let term = kq_term(&tree, args).unwrap_or_else(|e| format!("error: {e}"));
    run(term.as_bytes()).map_or_else(|e| format!("error: {e}"), |v| show(&v))
}

/// Runs `f`, returning its result and the time it took.
fn timed<T>(f: impl FnOnce() -> Result<T, String>) -> Result<(T, Duration), String> {
    let start = Instant::now();
    let v = f()?;
    Ok((v, start.elapsed()))
}

/// `qx kq-lua FILE.lua [ARGS...]`: parse, expand, compile and run the chunk as bytecode. Its output
/// goes to stdout; the time of each phase goes to stderr.
pub fn command(args: &[String]) -> Result<(), String> {
    let [file, rest @ ..] = args else {
        return Err("usage: qx kq-lua FILE.lua [ARGS...]".into());
    };
    let src = std::fs::read(file).map_err(|e| format!("{file}: {e}"))?;
    let rest: Vec<&str> = rest.iter().map(String::as_str).collect();
    let (tree, parse) = timed(|| luatree::kq_tree(&src, file))?;
    let (term, expand) = timed(|| kq_term(&tree, &rest))?;
    let (program, compile) = timed(|| ql::kernel::compile_bc(term.as_bytes()))?;
    let (v, run) = timed(program)?;
    eprintln!("parse {parse:?} expand {expand:?} compile {compile:?} run {run:?}");
    if let Value::Pair(p) = &v && matches!(&p.0, Value::Sym(s) if &**s == "error") {
        return Err(show(&p.1));
    }
    print!("{}", show(&v));
    Ok(())
}
