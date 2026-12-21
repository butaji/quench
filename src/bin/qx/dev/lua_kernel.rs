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

/// The KQ term of the surface program `text` (a file's forms): `expand` (`surface.qc`) run on the kernel.
pub fn expand(text: &str) -> Result<String, String> {
    let expansion = format!("(let ((expand {})) (expand (quote ({text}))))", compiled("qc/kernel/surface.qc"));
    Ok(show(&ql::kernel::run_source(expansion.as_bytes())?))
}

/// The program text of a language file: the shared core `lang.qc`, then the language's own file.
pub fn spec(path: &str) -> String {
    format!("{}\n{}", compiled("qc/kernel/lang.qc"), compiled(path))
}

/// The KQ term of the Lua chunk whose tree is `tree`, run with the arguments `args` as its `arg`
/// table: `lua.qc`'s definitions and the call, expanded by `surface.qc`. An argument is read as a KQ
/// datum, so a number is an int and anything else a symbol.
pub fn kq_term(tree: &str, args: &[&str]) -> Result<String, String> {
    kq_term_with(tree, &format!("(quote ({}))", args.join(" ")))
}

/// The KQ term of the Lua chunk whose tree is `tree`, run with the KQ expression `argv` as its arguments.
pub fn kq_term_with(tree: &str, argv: &str) -> Result<String, String> {
    expand(&format!("{}\n(lua-run (quote {tree}) {argv})", spec("qc/kernel/lua.qc")))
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

/// `qx kq-p1 FILE.lua`: the P1 residual of the chunk with its arguments dynamic, as a KQ program that
/// binds `argv` to the Lua arguments of the oracle and runs the residual (`qx kq-run` runs it). The
/// mix's wall time goes to stderr.
pub fn p1_command(args: &[String]) -> Result<(), String> {
    let [file] = args else {
        return Err("usage: qx kq-p1 FILE.lua".into());
    };
    let src = std::fs::read(file).map_err(|e| format!("{file}: {e}"))?;
    let tree = luatree::kq_tree(&src, file)?;
    let (residual, mix) = timed(|| super::laws::mix_residual(&kq_term_with(&tree, "argv")?, "()"))?;
    eprintln!("mix {mix:?}");
    println!("(let ((argv (quote ({})))) {})", super::laws::LUA_ARGS.join(" "), show(&residual));
    Ok(())
}
