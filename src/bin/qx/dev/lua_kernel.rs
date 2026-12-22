//! The Lua edge on the kernel: a chunk's tree (`parse`, qc/kernel/lua-syntax.qc), its program (`lua.qc` and
//! `surface.qc`, the expansion) and the run. `qx kq-lua FILE.lua [ARGS...]` runs a chunk as bytecode
//! and prints its output; the laws run the same path with the kernel or the bytecode VM.

use std::time::{Duration, Instant};

use ql::kernel::{Value, show, text};

use super::parse;

/// The source of `path`.
pub fn compiled(path: &str) -> &'static str {
    ql::qc::algebra::built_text(path).unwrap_or_else(|e| panic!("{e}"))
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
/// The chunk's `load` parses with the Lua front end, which the term binds as `lua-parser-fn`.
pub fn kq_term(tree: &str, args: &[&str]) -> Result<String, String> {
    let run = expand(&format!("{}\n(lua-run-p lua-parser-fn (quote {tree}) (quote ({})))", lua_spec(), args.join(" ")))?;
    Ok(format!("((fn (lua-parser-fn) {run}) {})", parse::parser_term("lua")?))
}

/// The program text of the Lua language: the shared core, the number text, the pattern matcher and the
/// libraries, then Lua's own semantics.
pub fn lua_spec() -> String {
    let files = ["qc/kernel/lang.qc", "qc/kernel/lua-num.qc", "qc/kernel/lua-pat.qc", "qc/kernel/lua.qc", "qc/kernel/lua-lib.qc"];
    files.iter().map(|f| compiled(f)).collect::<Vec<_>>().join("\n")
}

/// The KQ term of the Lua chunk whose tree is `tree`, run with the KQ expression `argv` as its arguments.
pub fn kq_term_with(tree: &str, argv: &str) -> Result<String, String> {
    expand(&format!("{}\n(lua-run (quote {tree}) {argv})", lua_spec()))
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
    let (tree, parse) = timed(|| parse::tree("lua", &src, file))?;
    let (term, expand) = timed(|| kq_term(&tree, &rest))?;
    let (program, compile) = timed(|| ql::kernel::compile_bc(term.as_bytes()))?;
    let (v, run) = timed(program)?;
    eprintln!("parse {parse:?} expand {expand:?} compile {compile:?} run {run:?}");
    if let Value::Pair(p) = &v && matches!(&p.0, Value::Sym(s) if &**s == "error") {
        return Err(text(&p.1));
    }
    print!("{}", text(&v));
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
    let tree = parse::tree("lua", &src, file)?;
    let (residual, mix) = timed(|| super::laws::mix_residual(&kq_term_with(&tree, "argv")?, "()"))?;
    eprintln!("mix {mix:?}");
    println!("(let ((argv (quote ({})))) {})", super::laws::LUA_ARGS.join(" "), show(&residual));
    Ok(())
}
