//! The front ends on the one grammar core (qc/kernel/syntax.qc): each language is the core and its
//! extension, run on the kernel. `qx parse LANG FILE` prints a file's tree; `qx parse-diff LANG FILE...`
//! diffs each file's tree against the oracle front end, in parallel, and prints the count that agree.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use ql::kernel::{Value, show, write};

use super::lua_kernel::{compiled, expand};

/// A language: its name, the files of its grammar (the core first), and its entry, a function of the
/// source's bytes and the chunk's name.
const LANGS: &[(&str, &[&str], &str)] = &[("lua", &["qc/kernel/syntax.qc", "qc/kernel/lua-syntax.qc"], "lua-parse")];

/// The KQ term of language `lang`'s parser: a function of a byte list and a name's byte list.
pub fn parser(lang: &str) -> Result<String, String> {
    let (_, files, entry) = LANGS.iter().find(|(n, _, _)| *n == lang).ok_or_else(|| format!("no language {lang}"))?;
    let text: Vec<&str> = files.iter().map(|f| compiled(f)).collect();
    expand(&format!("{}\n{entry}", text.join("\n")))
}

/// A byte list as KQ quoted data.
fn byte_list(bytes: &[u8]) -> String {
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

/// The tree of `src` named `name` by the parser term `parser`: its KQ text, or the language's error.
pub fn tree_with(parser: &str, src: &[u8], name: &str) -> Result<String, String> {
    let program = format!("({parser} {} {})", byte_list(src), byte_list(name.as_bytes()));
    let v = ql::kernel::run_bc_source(program.as_bytes())?;
    if let Value::Pair(p) = &v && matches!(&p.0, Value::Sym(s) if &**s == "error") {
        return Err(show(&p.1));
    }
    Ok(write(&v))
}

/// The tree of `src` named `name` in language `lang` (its parser expanded once per thread).
pub fn tree(lang: &str, src: &[u8], name: &str) -> Result<String, String> {
    tree_with(&parser_term(lang)?, src, name)
}

/// The KQ term of language `lang`'s parser, expanded once per thread.
pub fn parser_term(lang: &str) -> Result<String, String> {
    thread_local! {
        static PARSERS: std::cell::RefCell<Vec<(String, String)>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    let p = match PARSERS.with(|ps| ps.borrow().iter().find(|(l, _)| l == lang).map(|(_, p)| p.clone())) {
        Some(p) => p,
        None => {
            let p = parser(lang)?;
            PARSERS.with(|ps| ps.borrow_mut().push((lang.to_owned(), p.clone())));
            p
        }
    };
    Ok(p)
}

/// The oracle's tree for `src`, read back as KQ data so both sides print alike.
fn oracle(lang: &str, src: &[u8], name: &str) -> Result<String, String> {
    let text = match lang {
        "js" => super::jstree::kq_tree(src, name)?,
        _ => return Err(format!("no oracle for {lang}")),
    };
    normal(&text)
}

/// KQ data text as the kernel reads and prints it.
fn normal(text: &str) -> Result<String, String> {
    Ok(write(&ql::kernel::run_source(format!("(quote {text})").as_bytes())?))
}

/// `qx parse LANG FILE`: prints the file's tree.
pub fn command(args: &[String]) -> Result<(), String> {
    let [lang, file] = args else {
        return Err("usage: qx parse LANG FILE".into());
    };
    let src = std::fs::read(file).map_err(|e| format!("{file}: {e}"))?;
    println!("{}", tree(lang, &src, file)?);
    Ok(())
}

/// `qx parse-diff LANG FILE...`: each file's tree against the oracle's; prints the first few
/// disagreements and the count that agree. A file the oracle rejects must be rejected too.
pub fn diff(args: &[String]) -> Result<(), String> {
    let [lang, files @ ..] = args else {
        return Err("usage: qx parse-diff LANG FILE...".into());
    };
    let start = std::time::Instant::now();
    let next = AtomicUsize::new(0);
    let agree = AtomicUsize::new(0);
    let fails: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                let Ok(p) = parser(lang) else { return };
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(file) = files.get(i) else { break };
                    let Ok(src) = std::fs::read(file) else { continue };
                    let ours = tree_with(&p, &src, file);
                    let theirs = oracle(lang, &src, file);
                    match (&ours, &theirs) {
                        (Ok(a), Ok(b)) if a == b => {
                            agree.fetch_add(1, Ordering::Relaxed);
                        }
                        (Err(_), Err(_)) => {
                            agree.fetch_add(1, Ordering::Relaxed);
                        }
                        _ => {
                            let cut = |r: &Result<String, String>| match r {
                                Ok(t) => first_difference(t, theirs.as_deref().unwrap_or(ours.as_deref().unwrap_or(""))),
                                Err(e) => format!("error: {e}"),
                            };
                            fails.lock().expect("fails").push(format!("{file}\n  ours:   {}\n  oracle: {}", cut(&ours), cut(&theirs)));
                        }
                    }
                }
            });
        }
    });
    if parser(lang).is_err() {
        return Err(parser(lang).err().unwrap_or_default());
    }
    let fails = fails.into_inner().expect("fails");
    for f in fails.iter().take(8) {
        println!("{f}");
    }
    println!("{lang}: {} / {} agree ({:.1?})", agree.into_inner(), files.len(), start.elapsed());
    if fails.is_empty() { Ok(()) } else { Err(format!("{} disagree", fails.len())) }
}

/// The text of `a` around where it first differs from `b`.
fn first_difference(a: &str, b: &str) -> String {
    let at = a.bytes().zip(b.bytes()).position(|(x, y)| x != y).unwrap_or(a.len().min(b.len()));
    let from = a[..at].char_indices().rev().nth(60).map_or(0, |(i, _)| i);
    a[from..].chars().take(140).collect()
}
