//! The Lua edge on the kernel: a chunk's tree (`parse`, qc/kernel/syntax/lua.qc), its program (`lua.qc` and
//! `surface.qc`, the expansion) and the run. `qx kq-lua FILE.lua [ARGS...]` runs a chunk as bytecode
//! and prints its output; the laws run the same path with the kernel or the bytecode VM.

use std::time::{Duration, Instant};

use ql::kernel::{Value, text, write};

use super::parse;

/// The source of `path`.
pub fn compiled(path: &str) -> &'static str {
    super::source::built_text(path).unwrap_or_else(|e| panic!("{e}"))
}

/// The KQ term of the surface program `text` (a file's forms): `expand` (`surface.qc`) run on the kernel,
/// once the program passes the rules of `slow.qc`; a program that breaks one is refused with them.
pub fn expand(text: &str) -> Result<String, String> {
    let text = quote_strings(text);
    check(&text)?;
    expand_quoted(&text)
}

/// Where `expand_once` keeps expansions: `NAME.HASH.kq`, one per name (a new hash replaces the old file).
const EXPANDED: &str = "target/qx-expand";

/// `expand` of a text that doesn't depend on the program being run (a language's runtime, a parser),
/// kept on disk by the hash of the text and of the expander: it is expanded once per change of its
/// sources, not once per run. `name` names the text, so an old expansion of it is replaced.
pub fn expand_once(name: &str, text: &str) -> Result<String, String> {
    use std::hash::{Hash, Hasher};
    let mut h = std::hash::DefaultHasher::new();
    (compiled("qc/kernel/surface.qc"), compiled("qc/kernel/slow.qc"), compiled("qc/kernel/lib/table.qc"), compiled("qc/kernel/lib/list.qc"), text).hash(&mut h);
    let dir = super::root().join(EXPANDED);
    let file = dir.join(format!("{name}.{:016x}.kq", h.finish()));
    if let Ok(term) = std::fs::read_to_string(&file) {
        return Ok(term);
    }
    let term = expand(text)?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for old in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        if old.file_name().to_string_lossy().starts_with(&format!("{name}.")) {
            let _ = std::fs::remove_file(old.path());
        }
    }
    std::fs::write(&file, &term).map_err(|e| format!("{}: {e}", file.display()))?;
    Ok(term)
}

/// The record of the definitions that passed the rules, one key per line: a program is checked once per
/// change of its definitions or of the rules, not once per run.
const CHECKED: &str = "target/qx-slow-checked";

/// Refuses `text` (strings quoted) if its definitions break a rule of `slow.qc`. The rules read only the
/// definitions, so the call a run appends (a chunk's tree, the entry) doesn't make it a new program.
fn check(text: &str) -> Result<(), String> {
    use std::hash::{Hash, Hasher};
    let defs = definitions(text);
    let mut h = std::hash::DefaultHasher::new();
    (compiled("qc/kernel/lib/table.qc"), compiled("qc/kernel/lib/list.qc"), compiled("qc/kernel/slow.qc"), &defs).hash(&mut h);
    let key = format!("{:016x}", h.finish());
    let record = super::root().join(CHECKED);
    if std::fs::read_to_string(&record).is_ok_and(|r| r.lines().any(|l| l == key)) {
        return Ok(());
    }
    let found = ql::kernel::run_source(format!("({} (quote ({defs})))", checker()?).as_bytes())?;
    if !matches!(found, Value::Nil) {
        return Err(refusal(&found, text));
    }
    use std::io::Write;
    let _ = std::fs::create_dir_all(record.parent().unwrap_or(&record));
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&record) { let _ = writeln!(f, "{key}"); }
    Ok(())
}

/// The top-level `(define ...)` forms of `text` (strings quoted), in order.
fn definitions(text: &str) -> String {
    let b = text.as_bytes();
    let (mut out, mut i, mut depth, mut start) = (String::new(), 0, 0usize, 0);
    while i < b.len() {
        match b[i] {
            b';' => while i < b.len() && b[i] != b'\n' { i += 1 },
            b'"' => { i += 1; while i < b.len() && b[i] != b'"' { i += if b[i] == b'\\' { 2 } else { 1 } } }
            b'(' => { if depth == 0 { start = i } depth += 1 }
            b')' if depth > 0 => {
                depth -= 1;
                if depth == 0 && text[start..].starts_with("(define") { out.push_str(&text[start..=i]); out.push('\n') }
            }
            _ => {}
        }
        i += 1;
    }
    out
}

/// The expansion of `text`, its strings quoted, without the rules.
fn expand_quoted(text: &str) -> Result<String, String> {
    let expansion = format!("(let ((expand {})) (expand (quote ({text}))))", compiled("qc/kernel/surface.qc"));
    Ok(write(&ql::kernel::run_source(expansion.as_bytes())?))
}

/// The KQ term of `slow-check` (`slow.qc`), expanded once per process. The rules hold for `slow.qc`
/// itself: its own expansion is checked by the function it expands to.
fn checker() -> Result<&'static str, String> {
    static CHECKER: std::sync::OnceLock<Result<String, String>> = std::sync::OnceLock::new();
    CHECKER.get_or_init(|| {
        let src = quote_strings(&format!("{}\n{}\n{}", compiled("qc/kernel/lib/table.qc"), compiled("qc/kernel/lib/list.qc"), compiled("qc/kernel/slow.qc")));
        let term = expand_quoted(&format!("{src}\nslow-check"))?;
        let own = ql::kernel::run_source(format!("({term} (quote ({src})))").as_bytes())?;
        if matches!(own, Value::Nil) { Ok(term) } else { Err(refusal(&own, &src)) }
    }).as_ref().map(String::as_str).map_err(Clone::clone)
}

/// The message of the violations `found` (each (FUNCTION RULE WHAT FIX)) of the program `text`.
fn refusal(found: &Value, text: &str) -> String {
    let mut lines = vec!["slow QC refused (qc/kernel/LAWS.md):".to_owned()];
    let mut rest = found;
    while let Value::Pair(p) = rest {
        let parts = items(&p.0);
        let [f, rule, what, fix] = &parts[..] else { break };
        let name = text_of(f);
        lines.push(format!("  {}: {} in {name}: {}; fix: {}", place(&name, text), text_of(rule), words(what), text_of(fix)));
        rest = &p.1;
    }
    lines.join("\n")
}

fn items(v: &Value) -> Vec<Value> {
    let (mut out, mut rest) = (Vec::new(), v);
    while let Value::Pair(p) = rest { out.push(p.0.clone()); rest = &p.1 }
    out
}
fn text_of(v: &Value) -> String { text(v) }
fn words(v: &Value) -> String { items(v).iter().map(text).collect::<Vec<_>>().join(" ") }

/// The file and line of the definition of `name` in the program `text`: the QC source under qc/ that
/// holds the definition's first lines as they are in `text`, else its line in `text`.
fn place(name: &str, text: &str) -> String {
    let def = |t: &str| t.lines().position(|l| l.contains(&format!("(define ({name} ")) || l.contains(&format!("(define ({name})")));
    let Some(at) = def(text) else { return "program".to_owned() };
    let snippet: Vec<&str> = text.lines().skip(at).take(PLACE_LINES).collect();
    let snippet = snippet.join("\n");
    for path in qc_files(&super::root().join("qc")) {
        let Ok(t) = std::fs::read_to_string(&path) else { continue };
        let path = path.strip_prefix(super::root()).unwrap_or(&path).display().to_string();
        let t = quote_strings(&t);
        if let Some(i) = t.find(&snippet) { return format!("{path}:{}", t[..i].lines().count() + 1) }
    }
    format!("program line {}", at + 1)
}

/// The .qc files under `dir`, path-sorted.
fn qc_files(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() { out.extend(qc_files(&p)) } else if p.extension().is_some_and(|x| x == "qc") { out.push(p) }
    }
    out.sort();
    out
}

/// Lines of a definition that identify its source file.
const PLACE_LINES: usize = 3;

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
    let dir = super::root().join("qc/kernel/lib");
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
    let run = expand_once("lua-run-p", &format!("{}\n(fn (lua-tree lua-args) (lua-run-p lua-parser-fn lua-tree lua-args))", lua_spec()))?;
    Ok(format!("((fn (lua-parser-fn) ({run} (quote {tree}) (quote ({})))) {})", args.join(" "), parse::parser_term("lua")?))
}

/// The KQ term of `main`, a surface program over the Lua language, with the Lua parser bound as
/// `lua-parser-fn`: the quench binary's Lua entry (qc/qx/lua-main.qc).
pub fn main_term(main: &str) -> Result<String, String> {
    let run = expand(&format!("{}\n{main}", lua_spec()))?;
    Ok(format!("((fn (lua-parser-fn) {run}) {})", parse::parser_term("lua")?))
}

/// The program text of the Lua language: the shared cores (`spec`), Lua's number text and pattern
/// matcher, its semantics, then its libraries.
pub fn lua_spec() -> String {
    spec(&[
        "qc/kernel/lua-num.qc",
        "qc/kernel/lua-pat.qc",
        "qc/kernel/lua.qc",
        "qc/kernel/lua-stmt.qc",
        "qc/kernel/lua-table.qc",
        "qc/kernel/lua-iter.qc",
        "qc/kernel/lua-lib.qc",
        "qc/kernel/lua-str.qc",
    ])
}

/// The KQ term of the Lua chunk whose tree is `tree`, run with the KQ expression `argv` as its arguments.
pub fn kq_term_with(tree: &str, argv: &str) -> Result<String, String> {
    let run = expand_once(&format!("lua-run-{argv}"), &format!("{}\n(fn (lua-tree) (lua-run lua-tree {argv}))", lua_spec()))?;
    Ok(format!("({run} (quote {tree}))"))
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
    eprintln!("parse {parse:?} expand {expand:?} compile {compile:?} run {run:?} alloc {} words", ql::kernel::allocated_words());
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
    let (residual, mix) = timed(|| super::job::mix_residual(&kq_term_with(&tree, "argv")?, "()"))?;
    eprintln!("mix {mix:?}");
    println!("(let ((argv (quote ({})))) {})", super::job::LUA_ARGS.join(" "), write(&residual));
    Ok(())
}

