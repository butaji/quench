//! `qx ledger [--update]`: `rust-core.txt`, the ledger of what Rust keeps. Every `.rs` file under
//! `src/` and `qc-macro/src` has one line, `path class lines reason`: `cannot` (QuenchCode with
//! Cranelift cannot do it), `slower` (its reason starts `ref:`, a measurement) or `glue`
//! (scheduled for replacement). The ledger only shrinks: an unlisted file fails, and so does a
//! glue file with more lines than recorded. `--update` records lower counts.

use std::collections::BTreeMap;
use std::path::Path;

use super::session::root;

const LEDGER: &str = "rust-core.txt";
const SOURCES: &[&str] = &["src", "qc-macro/src"];
const CLASSES: [&str; 3] = ["cannot", "slower", "glue"];
const GLUE: &str = "glue";
const SLOWER: &str = "slower";
const MEASUREMENT: &str = "ref:";
const UPDATE: &str = "--update";

pub struct Entry {
    pub path: String,
    pub class: String,
    pub lines: usize,
    pub reason: String,
}

fn rust_files(dir: &Path, out: &mut Vec<String>) {
    for e in std::fs::read_dir(root().join(dir)).into_iter().flatten().flatten() {
        let rel = dir.join(e.file_name());
        if e.path().is_dir() {
            rust_files(&rel, out);
        } else if rel.extension().is_some_and(|x| x == "rs") {
            out.push(rel.to_string_lossy().into_owned());
        }
    }
}

fn line_count(path: &str) -> usize {
    std::fs::read_to_string(root().join(path)).map_or(0, |s| s.lines().count())
}

pub fn read() -> Result<Vec<Entry>, String> {
    let text = std::fs::read_to_string(root().join(LEDGER)).map_err(|e| format!("{LEDGER}: {e}"))?;
    text.lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .map(|l| {
            let mut f = l.splitn(4, ' ');
            let (path, class, lines, reason) = (f.next(), f.next(), f.next().and_then(|n| n.parse().ok()), f.next());
            match (path, class, lines, reason) {
                (Some(p), Some(c), Some(n), Some(r)) if CLASSES.contains(&c) => Ok(Entry { path: p.into(), class: c.into(), lines: n, reason: r.into() }),
                _ => Err(format!("{LEDGER}: bad line `{l}`")),
            }
        })
        .collect()
}

/// Everything wrong with the ledger as the tree is now: empty when it holds.
pub fn violations(entries: &[Entry]) -> Vec<String> {
    let mut files = Vec::new();
    SOURCES.iter().for_each(|d| rust_files(Path::new(d), &mut files));
    let listed: BTreeMap<&str, &Entry> = entries.iter().map(|e| (e.path.as_str(), e)).collect();
    let mut bad: Vec<String> = files.iter().filter(|f| !listed.contains_key(f.as_str())).map(|f| format!("{f}: not in {LEDGER}")).collect();
    for e in entries {
        let n = line_count(&e.path);
        if n == 0 {
            bad.push(format!("{}: listed but absent", e.path));
        } else if e.class == GLUE && n > e.lines {
            bad.push(format!("{}: glue grew from {} to {n} lines", e.path, e.lines));
        }
        if e.class == SLOWER && !e.reason.starts_with(MEASUREMENT) {
            bad.push(format!("{}: slower needs a `{MEASUREMENT}` measurement", e.path));
        }
    }
    bad
}

fn totals(entries: &[Entry]) {
    for class in CLASSES {
        let mine: Vec<_> = entries.iter().filter(|e| e.class == class).collect();
        println!("{class:<7} {:>4} files {:>6} lines", mine.len(), mine.iter().map(|e| line_count(&e.path)).sum::<usize>());
    }
}

/// Rewrites the ledger with each entry's current line count where it shrank.
fn update(entries: &[Entry]) -> Result<(), String> {
    let path = root().join(LEDGER);
    let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let mut out = String::new();
    for l in text.lines() {
        let cur = entries.iter().find(|e| l.starts_with(&format!("{} ", e.path)));
        match cur {
            Some(e) if line_count(&e.path) < e.lines => out.push_str(&format!("{} {} {} {}\n", e.path, e.class, line_count(&e.path), e.reason)),
            _ => out.push_str(&format!("{l}\n")),
        }
    }
    std::fs::write(&path, out).map_err(|e| e.to_string())
}

pub fn command(args: &[String]) -> Result<(), String> {
    let entries = read()?;
    if args.iter().any(|a| a == UPDATE) {
        update(&entries)?;
    }
    totals(&entries);
    let bad = violations(&read()?);
    bad.iter().for_each(|b| println!("{b}"));
    if bad.is_empty() { Ok(()) } else { Err(format!("{} ledger violations", bad.len())) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rust keeps only what QuenchCode with Cranelift cannot do: every file is listed and no glue grows.
    #[test]
    fn the_ledger_holds() {
        let bad = violations(&read().unwrap());
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }
}
