//! `qx re-diff FILE|@LIST`: the RegExp patterns of JS files (their literals, and the string arguments of
//! `RegExp(...)` and `new RegExp(...)`) are written to /tmp/re-corpus.txt, one per line as `FLAGS PATTERN`
//! with the pattern's bytes escaped (`\xHH`). Each pair is parsed by the QC grammar (`js-regex-parse`,
//! qc/kernel/js-regex.qc) and by OXC's lowering (`ql::js::re_tree`), and the two trees are compared as KQ data.
//! Prints the count that agree; both trees of the first few that do not; every disagreement in /tmp/re-diff.txt.

use std::collections::BTreeSet;

use ql::block::read::Atom;
use ql::block::{Blocks, Ref};
use ql::kernel::{Value, show};

use super::jstree::put;
use super::parse::{byte_list, regex_parser};

const CORPUS: &str = "/tmp/re-corpus.txt";
const DIFF_LOG: &str = "/tmp/re-diff.txt";
/// Pairs per compiled batch.
const BATCH: usize = 64;

/// A RegExp: its pattern's bytes and its flags.
type Pair = (Vec<u8>, Vec<u8>);

fn str_of<'a>(b: &'a Blocks, r: Ref) -> Option<&'a [u8]> {
    match b.atom(r) {
        Atom::Str(s) => Some(s),
        _ => None,
    }
}

/// Whether the node `r` is headed by the tag `tag`.
fn tag_is(b: &Blocks, r: Ref, tag: &str) -> bool {
    b.list(r).and_then(|items| items.first().copied()).and_then(|h| str_of(b, h)) == Some(tag.as_bytes())
}

/// The value of a JS string literal node `(Str VALUE)`.
fn string_lit(b: &Blocks, r: Ref) -> Option<Vec<u8>> {
    let items = b.list(r)?;
    match items {
        [h, v] if str_of(b, *h) == Some(b"Str") => str_of(b, *v).map(<[u8]>::to_vec),
        _ => None,
    }
}

/// Collects the RegExps of the tree at `r`: literals `(RegExp PATTERN FLAGS)` and calls of the global
/// `RegExp` with a string pattern (and a string flags argument, or none).
fn collect(b: &Blocks, r: Ref, out: &mut Vec<Pair>) {
    let Some(items) = b.list(r) else { return };
    if let Some(&head) = items.first() {
        match str_of(b, head) {
            Some(b"RegExp") if items.len() == 3 => {
                if let (Some(p), Some(f)) = (str_of(b, items[1]), str_of(b, items[2])) {
                    out.push((p.to_vec(), f.to_vec()));
                }
            }
            Some(b"Call") | Some(b"New") if items.len() == 3 => {
                let callee_is_regexp = tag_is(b, items[1], "Ident")
                    && b.list(items[1]).and_then(|c| c.get(1).copied()).and_then(|n| str_of(b, n)) == Some(b"RegExp");
                if let (true, Some(args)) = (callee_is_regexp, b.list(items[2])) {
                    match args {
                        [p] => {
                            if let Some(p) = string_lit(b, *p) {
                                out.push((p, Vec::new()));
                            }
                        }
                        [p, f] => {
                            if let (Some(p), Some(f)) = (string_lit(b, *p), string_lit(b, *f)) {
                                out.push((p, f));
                            }
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    for &x in items {
        collect(b, x, out);
    }
}

/// The RegExps of the JS files `files` (a file that does not parse contributes none).
fn corpus(files: &[String]) -> Result<(BTreeSet<Pair>, usize), String> {
    let mut found = Vec::new();
    let mut unparsed = 0;
    for f in files {
        let src = std::fs::read(f).map_err(|e| format!("{f}: {e}"))?;
        let Ok(text) = std::str::from_utf8(&src) else {
            unparsed += 1;
            continue;
        };
        scan_literals(&src, &mut found);
        let mut b = Blocks::default();
        match ql::js::parse_with_mode(&mut b, text, f, f.ends_with(".mjs")) {
            Ok(root) => collect(&b, root, &mut found),
            Err(_) => unparsed += 1,
        }
    }
    // the runtime passes the empty source as (?:) (es-re.qc)
    let pairs: BTreeSet<Pair> = found.into_iter().map(|(p, f)| if p.is_empty() { (b"(?:)".to_vec(), f) } else { (p, f) }).collect();
    Ok((pairs, unparsed))
}

/// A byte as the corpus file writes it: printable ASCII as itself (but not a backslash), else `\xHH`.
fn escape(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    for &c in bytes {
        if (0x21..=0x7e).contains(&c) && c != b'\\' {
            out.push(c as char);
        } else {
            out.push_str(&format!("\\x{c:02x}"));
        }
    }
    out
}

/// The QC grammar's tree of each pair (or its error), in batches compiled once each.
fn qc_trees(pairs: &[Pair]) -> Vec<Result<String, String>> {
    let Ok(parser) = regex_parser() else {
        return pairs.iter().map(|_| Err("no regex parser".to_owned())).collect();
    };
    let mut out = Vec::with_capacity(pairs.len());
    for chunk in pairs.chunks(BATCH) {
        let calls: Vec<String> = chunk.iter().map(|(p, f)| format!("(p {} {})", byte_list(p), byte_list(f))).collect();
        let list = calls.iter().rev().fold("(quote ())".to_owned(), |tail, c| format!("(%cons {c} {tail})"));
        let program = format!("((fn (p) {list}) {parser})");
        match ql::kernel::run_bc_source(program.as_bytes()) {
            Ok(v) => {
                let mut rest = &v;
                while let Value::Pair(p) = rest {
                    out.push(qc_result(&p.0));
                    rest = &p.1;
                }
            }
            Err(_) => {
                for (p, f) in chunk {
                    let one = format!("((fn (p) (p {} {})) {parser})", byte_list(p), byte_list(f));
                    out.push(match ql::kernel::run_bc_source(one.as_bytes()) {
                        Ok(v) => qc_result(&v),
                        Err(e) => Err(format!("parser fault: {e}")),
                    });
                }
            }
        }
    }
    out
}

/// One parse's result: its tree's text, or the error message.
fn qc_result(v: &Value) -> Result<String, String> {
    if let Value::Pair(p) = v && matches!(&p.0, Value::Sym(s) if &**s == "error") {
        return Err(show(&p.1));
    }
    Ok(show(v))
}

/// OXC's tree of the pair as KQ data (normalized by the kernel like the QC side), or its error.
fn oxc_tree(p: &[u8], f: &[u8]) -> Result<String, String> {
    let flags = String::from_utf8_lossy(f);
    let mut b = Blocks::default();
    let root = ql::js::re_tree(&mut b, p, &flags)?;
    let mut text = String::new();
    put(&b, root, &mut text);
    let v = ql::kernel::run_source(format!("(quote {text})").as_bytes())?;
    Ok(show(&v))
}

/// `qx re-diff FILE|@LIST`: the RegExps of the JS files, written to the corpus and compared.
pub fn command(args: &[String]) -> Result<(), String> {
    let mut files: Vec<String> = Vec::new();
    for g in args {
        match g.strip_prefix('@') {
            Some(list) => files.extend(std::fs::read_to_string(list).map_err(|e| format!("{list}: {e}"))?.lines().map(str::to_owned)),
            None => files.push(g.clone()),
        }
    }
    if files.is_empty() {
        return Err("usage: qx re-diff FILE|@LIST".into());
    }
    let (pairs, unparsed) = corpus(&files)?;
    let pairs: Vec<Pair> = pairs.into_iter().collect();
    let corpus_text: String = pairs.iter().map(|(p, f)| format!("{} {}\n", String::from_utf8_lossy(f), escape(p))).collect();
    std::fs::write(CORPUS, corpus_text).map_err(|e| format!("{CORPUS}: {e}"))?;
    let qc = qc_trees(&pairs);
    let mut agree = 0usize;
    let mut fails = Vec::new();
    for ((p, f), q) in pairs.iter().zip(qc) {
        let o = oxc_tree(p, f);
        match (&q, &o) {
            (Ok(a), Ok(b)) if a == b => agree += 1,
            (Err(_), Err(_)) => agree += 1,
            _ => {
                let show_one = |r: &Result<String, String>| match r {
                    Ok(t) => t.chars().take(300).collect::<String>(),
                    Err(e) => format!("error: {e}"),
                };
                fails.push(format!("/{}/{}\n  qc:   {}\n  oxc:  {}", escape(p), String::from_utf8_lossy(f), show_one(&q), show_one(&o)));
            }
        }
    }
    std::fs::write(DIFF_LOG, fails.join("\n")).map_err(|e| format!("{DIFF_LOG}: {e}"))?;
    for f in fails.iter().take(6) {
        println!("{f}");
    }
    println!("re: {agree} / {} agree ({} files unparsed); corpus in {CORPUS}, disagreements in {DIFF_LOG}", pairs.len(), unparsed);
    if fails.is_empty() { Ok(()) } else { Err(format!("{} disagree", fails.len())) }
}

/// The regex literal candidates of a source text, by a lexical scan: `/.../flags` where a `/` starts an
/// operand (after nothing, an operator, punctuation or a keyword such as `return`), skipping comments,
/// strings and templates. It also finds the literals of files that do not parse (the early-error tests).
fn scan_literals(text: &[u8], out: &mut Vec<Pair>) {
    const KEYWORDS: &[&[u8]] = &[b"return", b"typeof", b"instanceof", b"in", b"of", b"new", b"delete", b"void", b"throw", b"case", b"do", b"else", b"yield", b"await"];
    let n = text.len();
    let mut i = 0;
    let mut operand_next = true;
    while i < n {
        let c = text[i];
        match c {
            b' ' | b'\t' | b'\r' | b'\n' => i += 1,
            b'/' if text.get(i + 1) == Some(&b'/') => {
                while i < n && text[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if text.get(i + 1) == Some(&b'*') => {
                i += 2;
                while i + 1 < n && !(text[i] == b'*' && text[i + 1] == b'/') {
                    i += 1;
                }
                i += 2;
            }
            b'/' if operand_next => {
                let start = i + 1;
                let mut j = start;
                let mut class = false;
                let mut ok = false;
                while j < n && text[j] != b'\n' {
                    match text[j] {
                        b'\\' => j += 1,
                        b'[' => class = true,
                        b']' => class = false,
                        b'/' if !class => {
                            ok = true;
                            break;
                        }
                        _ => {}
                    }
                    j += 1;
                }
                if ok {
                    let mut k = j + 1;
                    while k < n && text[k].is_ascii_alphanumeric() {
                        k += 1;
                    }
                    out.push((text[start..j].to_vec(), text[j + 1..k].to_vec()));
                    i = k;
                } else {
                    i = j.max(i + 1);
                }
                operand_next = false;
            }
            b'/' => {
                operand_next = true;
                i += 1;
            }
            b'\'' | b'"' | b'`' => {
                let mut j = i + 1;
                while j < n && text[j] != c {
                    if text[j] == b'\\' {
                        j += 1;
                    }
                    j += 1;
                }
                i = j + 1;
                operand_next = false;
            }
            b'a'..=b'z' | b'A'..=b'Z' | b'_' | b'$' | b'0'..=b'9' => {
                let mut j = i;
                while j < n && (text[j].is_ascii_alphanumeric() || text[j] == b'_' || text[j] == b'$') {
                    j += 1;
                }
                operand_next = KEYWORDS.contains(&&text[i..j]);
                i = j;
            }
            b')' | b']' => {
                operand_next = false;
                i += 1;
            }
            _ => {
                operand_next = true;
                i += 1;
            }
        }
    }
}
