//! The front ends on the one grammar core (qc/kernel/syntax/core.qc): each language is the core and its
//! extension, run on the kernel. `qx parse LANG FILE` prints a file's tree; `qx parse-diff LANG FILE...`
//! diffs each file's tree against the oracle front end, in parallel, and prints the count that agree.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use ql::kernel::{Value, show, write};

use super::lua_kernel::{compiled, expand};

/// A language: its name, the files of its grammar (the core first), and its entry, a function of the
/// source's bytes and the chunk's name.
/// Files per compiled batch.
const BATCH: usize = 32;

const LANGS: &[(&str, &[&str], &str)] = &[
    ("qc", &["qc/kernel/lib/list.qc", "qc/kernel/syntax/core.qc", "qc/kernel/syntax/qc.qc"], "qc-parse"),
    ("lua", &["qc/kernel/lib/list.qc", "qc/kernel/syntax/core.qc", "qc/kernel/syntax/lua.qc"], "lua-parse"),
    ("js", &["qc/kernel/lib/table.qc", "qc/kernel/lib/list.qc", "qc/kernel/syntax/core.qc", "qc/kernel/syntax/js-lex.qc", "qc/kernel/syntax/js-regex.qc", "qc/kernel/syntax/js-regex-class.qc", "qc/kernel/syntax/js.qc"], "js-parse"),
    // the JS front end as the runtime binds it: the script parser and the RegExp pattern parser, one grammar
    ("js-front", &["qc/kernel/lib/table.qc", "qc/kernel/lib/list.qc", "qc/kernel/syntax/core.qc", "qc/kernel/syntax/js-lex.qc", "qc/kernel/syntax/js-regex.qc", "qc/kernel/syntax/js-regex-class.qc", "qc/kernel/syntax/js.qc"], "(%cons js-parse js-regex-parse)"),
];

/// The KQ term of language `lang`'s parser: a function of a byte list and a name's byte list.
pub fn parser(lang: &str) -> Result<String, String> {
    parser_in(lang, None)
}

/// Language `lang`'s parser with its grammar read from the tree `root` (a worktree), or from the
/// sources this binary was built from.
fn parser_in(lang: &str, root: Option<&str>) -> Result<String, String> {
    let (_, files, entry) = LANGS.iter().find(|(n, _, _)| *n == lang).ok_or_else(|| format!("no language {lang}"))?;
    let text: Vec<String> = match root {
        None => files.iter().map(|f| compiled(f).to_owned()).collect(),
        Some(r) => files.iter().map(|f| super::source::checked_text(&format!("{r}/{f}"))).collect::<Result<_, _>>()?,
    };
    let text = format!("{}\n{entry}", text.join("\n"));
    match root {
        None => super::lua_kernel::expand_once(&format!("parser-{lang}"), &text),
        Some(_) => expand(&text),
    }
}

/// A byte list as KQ quoted data.
pub fn byte_list(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 4 + 10);
    out.push_str("(quote (");
    for (i, b) in bytes.iter().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        out.push_str(&b.to_string());
    }
    out.push_str("))");
    out
}

/// A parse's input: the source, its name, and whether it is a module (its goal symbol).
pub struct Input<'a> {
    pub src: &'a [u8],
    pub name: &'a str,
    pub module: bool,
}

/// The call of the parser bound to `p` on `input`: (p BYTES NAME GOAL).
fn call(input: &Input<'_>) -> String {
    let goal = if input.module { "module" } else { "script" };
    format!("(p {} {} (quote {goal}))", byte_list(input.src), byte_list(input.name.as_bytes()))
}

/// The result of one parse: the tree's KQ text, or the language's error.
fn result(v: &Value) -> Result<String, String> {
    if let Value::Pair(p) = v && matches!(&p.0, Value::Sym(s) if &**s == "error") {
        return Err(show(&p.1));
    }
    Ok(write(v))
}

/// The trees of `inputs` by the parser term `parser`, compiled once for the batch. A fault in the
/// parser itself (not a syntax error) fails the whole batch, so the batch is then parsed one by one.
pub fn trees_with(parser: &str, inputs: &[Input<'_>]) -> Vec<Result<String, String>> {
    let calls: Vec<String> = inputs.iter().map(call).collect();
    let list = calls.iter().rev().fold("(quote ())".to_owned(), |tail, c| format!("(%cons {c} {tail})"));
    let program = format!("((fn (p) {list}) {parser})");
    match ql::kernel::run_source(program.as_bytes()) {
        Ok(v) => {
            let mut out = Vec::new();
            let mut rest = &v;
            while let Value::Pair(p) = rest {
                out.push(result(&p.0));
                rest = &p.1;
            }
            out
        }
        Err(e) if inputs.len() == 1 => vec![Err(format!("parser fault: {e}"))],
        Err(_) => inputs.iter().map(|i| trees_with(parser, std::slice::from_ref(i)).remove(0)).collect(),
    }
}

/// The tree of `src` named `name` by the parser term `parser`.
pub fn tree_with(parser: &str, src: &[u8], name: &str) -> Result<String, String> {
    trees_with(parser, &[Input { src, name, module: name.ends_with(".mjs") }]).remove(0)
}

/// The tree of `src` named `name` in language `lang` (its parser expanded once per thread).
pub fn tree(lang: &str, src: &[u8], name: &str) -> Result<String, String> {
    tree_with(&parser_term(lang)?, src, name)
}

/// Language `lang`'s parser term, expanded once per thread.
pub fn parser_term(lang: &str) -> Result<String, String> {
    thread_local! {
        static PARSERS: std::cell::RefCell<Vec<(String, String)>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    if let Some(p) = PARSERS.with(|ps| ps.borrow().iter().find(|(l, _)| l == lang).map(|(_, p)| p.clone())) {
        return Ok(p);
    }
    let p = parser(lang)?;
    PARSERS.with(|ps| ps.borrow_mut().push((lang.to_owned(), p.clone())));
    Ok(p)
}

/// Whether a Test262 file is a module test (`flags: [module]` in its front matter).
fn is_module(src: &[u8], name: &str) -> bool {
    if name.ends_with(".mjs") {
        return true;
    }
    let text = String::from_utf8_lossy(src);
    let Some(meta) = text.split("/*---").nth(1).and_then(|m| m.split("---*/").next()) else { return false };
    meta.lines().any(|l| l.trim_start().starts_with("flags:") && l.contains("module"))
}

/// The oracle: a file of `PATH\tTREE` lines, a tree as `normal` prints it or `!error` for a source the
/// oracle rejects. `PATH` is relative (test262's `test/...`) and names every file whose path ends with it.
/// The trees were printed by the retired OXC front end (/mnt/project-files/js-oracle/, with the reviewed
/// corrections listed there) and are now the golden trees of the grammar.
struct Oracle(std::collections::HashMap<String, String>);

impl Oracle {
    fn load(path: &str) -> Result<Oracle, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
        Ok(Oracle(text.lines().filter_map(|l| l.split_once('\t')).map(|(k, t)| (k.to_owned(), t.to_owned())).collect()))
    }

    /// The tree of the file `name`: the entry whose path `name` ends with.
    fn tree(&self, lang: &str, src: &[u8], name: &str) -> Result<String, String> {
        if lang == "qc" {
            // QC's oracle is the kernel's seed reader
            return normal(lang, &format!("({})", ql::kernel::read(src)?.iter().map(write).collect::<Vec<_>>().join(" ")));
        }
        let hit = std::iter::once(name).chain(name.match_indices('/').map(|(i, _)| &name[i + 1..])).find_map(|k| self.0.get(k));
        match hit.map(String::as_str) {
            None => Err(format!("{name}: not in the oracle")),
            Some("!error") => Err("rejected".into()),
            Some(t) => Ok(t.to_owned()),
        }
    }
}

/// KQ data text as the kernel reads and prints it, with what differs by design blanked: a JS
/// tagged template's site, unique per template but numbered by each front end its own way.
fn normal(lang: &str, text: &str) -> Result<String, String> {
    let v = ql::kernel::run_source(format!("(quote {text})").as_bytes())?;
    Ok(write(&if lang == "js" { blank_sites(&v) } else { v }))
}

/// `v` with the site of every TagTmpl node set to 0.
fn blank_sites(v: &Value) -> Value {
    let Value::Pair(_) = v else { return v.clone() };
    let mut items = Vec::new();
    let mut rest = v;
    while let Value::Pair(p) = rest {
        items.push(blank_sites(&p.0));
        rest = &p.1;
    }
    let tag = show(&items[0]);
    if tag == "(str 84 97 103 84 109 112 108)" && items.len() == 4 {
        items[3] = Value::Int(0);
    }
    // An assignment target's parenthesized flag: OXC's lowering sets it from the byte before the target.
    if tag == "(str 73 100 101 110 116)" && items.len() == 3 {
        items[2] = Value::Int(0);
    }
    items.into_iter().rev().fold(rest.clone(), |tail, x| Value::Pair(std::rc::Rc::new((x, tail))))
}

/// `qx parse [--root DIR] LANG FILE`: prints the file's tree.
pub fn command(args: &[String]) -> Result<(), String> {
    let (root, args) = match args {
        [flag, dir, rest @ ..] if flag == "--root" => (Some(dir.as_str()), rest),
        _ => (None, args),
    };
    let [lang, file] = args else {
        return Err("usage: qx parse [--root DIR] LANG FILE".into());
    };
    let src = std::fs::read(file).map_err(|e| format!("{file}: {e}"))?;
    let module = is_module(&src, file);
    println!("{}", trees_with(&parser_in(lang, root)?, &[Input { src: &src, name: file, module }]).remove(0)?);
    Ok(())
}

/// `qx parse-diff [--root DIR] LANG ORACLE FILE|@LIST...`: each file's tree against the oracle's (`Oracle`;
/// for QC, ORACLE is `-` and the oracle is the kernel's seed reader); prints the first few disagreements and
/// the count that agree. A file the oracle rejects must be rejected too.
pub fn diff(args: &[String]) -> Result<(), String> {
    // `--root DIR`: the grammar's sources from the tree DIR
    let (root, args) = match args {
        [flag, dir, rest @ ..] if flag == "--root" => (Some(dir.as_str()), rest),
        _ => (None, args),
    };
    let [lang, oracle, given @ ..] = args else {
        return Err("usage: qx parse-diff [--root DIR] LANG ORACLE FILE|@LIST...".into());
    };
    let oracle = if lang == "qc" { Oracle(std::collections::HashMap::new()) } else { Oracle::load(oracle)? };
    // `@LIST` names a file of paths, one per line
    let mut files: Vec<String> = Vec::new();
    for g in given {
        match g.strip_prefix('@') {
            Some(list) => files.extend(std::fs::read_to_string(list).map_err(|e| format!("{list}: {e}"))?.lines().map(str::to_owned)),
            None => files.push(g.clone()),
        }
    }
    let files = &files[..];
    let start = std::time::Instant::now();
    let next = AtomicUsize::new(0);
    let agree = AtomicUsize::new(0);
    let fails: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    std::thread::scope(|s| {
        for _ in 0..threads {
            ql::big_stack().spawn_scoped(s, || {
                let Ok(p) = parser_in(lang, root) else { return };
                loop {
                    let i = next.fetch_add(BATCH, Ordering::Relaxed);
                    if i >= files.len() {
                        break;
                    }
                    let batch = &files[i..(i + BATCH).min(files.len())];
                    let srcs: Vec<Vec<u8>> = batch.iter().map(|f| std::fs::read(f).unwrap_or_default()).collect();
                    let inputs: Vec<Input<'_>> =
                        batch.iter().zip(&srcs).map(|(f, s)| Input { src: s, name: f, module: is_module(s, f) }).collect();
                    for (input, ours) in inputs.iter().zip(trees_with(&p, &inputs)) {
                        let ours = ours.and_then(|t| normal(lang, &t));
                        let theirs = oracle.tree(lang, input.src, input.name);
                        match (&ours, &theirs) {
                            (Ok(a), Ok(b)) if a == b => {
                                agree.fetch_add(1, Ordering::Relaxed);
                            }
                            (Err(_), Err(_)) => {
                                agree.fetch_add(1, Ordering::Relaxed);
                            }
                            _ => {
                                let cut = |r: &Result<String, String>, other: &Result<String, String>| match r {
                                    Ok(t) => first_difference(t, other.as_deref().unwrap_or("")),
                                    Err(e) => format!("error: {}", e.chars().take(200).collect::<String>()),
                                };
                                let line = format!("{}\n  ours:   {}\n  oracle: {}", input.name, cut(&ours, &theirs), cut(&theirs, &ours));
                                fails.lock().expect("fails").push(line);
                            }
                        }
                    }
                }
            }).expect("spawn parse-diff thread");
        }
    });
    parser_in(lang, root)?;
    let mut fails = fails.into_inner().expect("fails");
    fails.sort();
    let tree = root.map_or("built".to_owned(), |r| r.trim_end_matches('/').rsplit('/').next().unwrap_or("root").to_owned());
    let log = format!("/tmp/parse-diff-{lang}-{tree}.txt");
    std::fs::write(&log, fails.join("\n")).map_err(|e| format!("{log}: {e}"))?;
    for f in fails.iter().take(8) {
        println!("{f}");
    }
    println!("{lang}: {} / {} agree ({:.1?}); every disagreement in {log}", agree.into_inner(), files.len(), start.elapsed());
    if fails.is_empty() { Ok(()) } else { Err(format!("{} disagree", fails.len())) }
}

/// The text of `a` around where it first differs from `b`.
fn first_difference(a: &str, b: &str) -> String {
    let at = a.bytes().zip(b.bytes()).position(|(x, y)| x != y).unwrap_or(a.len().min(b.len()));
    let from = a[..at].char_indices().rev().nth(60).map_or(0, |(i, _)| i);
    a[from..].chars().take(140).collect()
}

