//! The Lua edge on the kernel: a chunk's tree (`parse`, qc/kernel/lua-syntax.qc), its program (`lua.qc` and
//! `surface.qc`, the expansion) and the run. `qx kq-lua FILE.lua [ARGS...]` runs a chunk as bytecode
//! and prints its output; the laws run the same path with the kernel or the bytecode VM.

use std::time::{Duration, Instant};

use ql::kernel::{Value, text, write};

use super::parse;

/// The source of `path`.
pub fn compiled(path: &str) -> &'static str {
    ql::qc::source::built_text(path).unwrap_or_else(|e| panic!("{e}"))
}

/// The KQ term of the surface program `text` (a file's forms): `expand` (`surface.qc`) run on the kernel.
pub fn expand(text: &str) -> Result<String, String> {
    let text = quote_strings(text);
    let expansion = format!("(let ((expand {})) (expand (quote ({text}))))", compiled("qc/kernel/surface.qc"));
    Ok(write(&ql::kernel::run_source(expansion.as_bytes())?))
}

/// `text` with each string literal outside quoted data written `(quote "...")`: a string is the symbol
/// of its text, and the expansion, which quotes the whole program, keeps it a constant that way.
fn quote_strings(text: &str) -> String {
    let b = text.as_bytes();
    let (mut out, mut i, mut quoted) = (Vec::with_capacity(b.len()), 0, vec![false]);
    while i < b.len() {
        let c = b[i];
        let start = i;
        i += 1;
        match c {
            b';' => while i < b.len() && b[i] != b'\n' { i += 1 },
            b'"' => {
                while i < b.len() && b[i] != b'"' { i += if b[i] == b'\\' { 2 } else { 1 } }
                i = (i + 1).min(b.len());
                let lit = &b[start..i];
                if *quoted.last().unwrap_or(&false) { out.extend_from_slice(lit) } else { out.extend_from_slice(b"(quote "); out.extend_from_slice(lit); out.push(b')') }
                continue;
            }
            b'(' => {
                let head = text[i..].trim_start();
                let q = *quoted.last().unwrap_or(&false) || head.strip_prefix("quote").is_some_and(|r| r.starts_with(|c: char| c.is_whitespace()));
                quoted.push(q);
            }
            b')' => { if quoted.len() > 1 { quoted.pop(); } }
            _ => {}
        }
        out.extend_from_slice(&b[start..i]);
    }
    String::from_utf8(out).expect("whole literals and bytes of UTF-8 text are copied")
}

/// The program text of a language file: the shared core `lang.qc`, the shared builtin core
/// `qc/kernel/lib/*.qc` (`f64.qc` first, the rest in name order), then the language's own files.
pub fn spec(paths: &[&str]) -> String {
    let dir = ql::root().join("qc/kernel/lib");
    let mut libs: Vec<String> = std::fs::read_dir(&dir).into_iter().flatten()
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| n.ends_with(".qc") && n != "f64.qc")
        .collect();
    libs.sort();
    let mut text = format!("{}\n{}", compiled("qc/kernel/lang.qc"), compiled("qc/kernel/lib/f64.qc"));
    for l in libs {
        text.push('\n');
        text.push_str(compiled(&format!("qc/kernel/lib/{l}")));
    }
    for p in paths {
        text.push('\n');
        text.push_str(compiled(p));
    }
    text
}

/// The KQ term of the Lua chunk whose tree is `tree`, run with the arguments `args` as its `arg`
/// table: `lua.qc`'s definitions and the call, expanded by `surface.qc`. An argument is read as a KQ
/// datum, so a number is an int and anything else a symbol.
/// The chunk's `load` parses with the Lua front end, which the term binds as `lua-parser-fn`.
pub fn kq_term(tree: &str, args: &[&str]) -> Result<String, String> {
    let run = expand(&format!("{}\n(lua-run-p lua-parser-fn (quote {tree}) (quote ({})))", lua_spec(), args.join(" ")))?;
    Ok(format!("((fn (lua-parser-fn) {run}) {})", parse::parser_term("lua")?))
}

/// The program text of the Lua language: the shared cores (`spec`), Lua's number text and pattern
/// matcher, its semantics, then its libraries.
pub fn lua_spec() -> String {
    spec(&["qc/kernel/lua-num.qc", "qc/kernel/lua-pat.qc", "qc/kernel/lua.qc", "qc/kernel/lua-lib.qc", "qc/kernel/lua-str.qc"])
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
    println!("(let ((argv (quote ({})))) {})", super::laws::LUA_ARGS.join(" "), write(&residual));
    Ok(())
}

/// Functions shown by `qx kq-prof`.
const PROFILE_TOP: usize = 30;

/// `qx kq-prof FILE.lua [ARGS...]` or `qx kq-prof FILE.qc...`: runs the program counting the instructions
/// each QC function ran and its entries, and prints the total and the top functions by instructions
/// (functions of one name summed), with instructions per entry.
pub fn profile(args: &[String]) -> Result<(), String> {
    let term = match args {
        [file, rest @ ..] if file.ends_with(".lua") => {
            let src = std::fs::read(file).map_err(|e| format!("{file}: {e}"))?;
            let rest: Vec<&str> = rest.iter().map(String::as_str).collect();
            kq_term(&parse::tree("lua", &src, file)?, &rest)?
        }
        [_, ..] => {
            let text = args.iter().map(|f| std::fs::read_to_string(f).map_err(|e| format!("{f}: {e}"))).collect::<Result<Vec<_>, _>>()?;
            expand(&text.join("\n"))?
        }
        [] => return Err("usage: qx kq-prof FILE.lua [ARGS...] | FILE.qc...".into()),
    };
    let (v, by) = ql::kernel::profile_bc_source(term.as_bytes());
    let mut sums: Vec<(String, u64, u64)> = Vec::new();
    for (n, i, e) in by {
        match sums.iter_mut().find(|s| s.0 == *n) { Some(s) => { s.1 += i; s.2 += e } None => sums.push((n.to_string(), i, e)) }
    }
    sums.sort_by(|a, b| b.1.cmp(&a.1));
    let total: u64 = sums.iter().map(|s| s.1).sum();
    println!("total {total} instructions in {} functions", sums.len());
    println!("{:>14} {:>6} {:>12} {:>8}  function", "instructions", "%", "entries", "per");
    for (n, i, e) in sums.iter().take(PROFILE_TOP) {
        println!("{i:>14} {:>6.2} {e:>12} {:>8}  {n}", 100.0 * *i as f64 / total.max(1) as f64, i / (*e).max(1));
    }
    if let Err(e) = v { eprintln!("the run failed: {e}") }
    Ok(())
}
