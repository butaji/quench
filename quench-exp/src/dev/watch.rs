//! `qx watch [-o OUT]`: rebuilds OUT whenever a QuenchCode source changes, prints one line for the
//! build (`built OUT in T ms`, or the compile error and `(not built)`), then runs the laws the
//! change can affect, Lua programs under the binary just built.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use super::quench::{build, out_path};
use super::laws::report_matching;
use super::session::root;

/// The tree watched, under the crate root, and the extension of its sources.
const WATCHED: &str = "qc";
const SOURCE_EXT: &str = "qc";
/// How often the sources' modification times are read.
const POLL: Duration = Duration::from_millis(100);

/// Which laws a changed source can affect: its file name's prefix, and the laws' name prefix.
/// A source matching no row affects every law.
const AFFECTS: &[(&str, &str)] = &[("lua-interp", "mix/"), ("lua", "lua/"), ("mix", "mix/"), ("qc-interp", "mix/"), ("interp", "mix/")];

/// Every source under the watched tree with its modification time, in path order.
fn sources(dir: &Path, out: &mut Vec<(PathBuf, SystemTime)>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else { continue };
        if meta.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|x| x == SOURCE_EXT) {
            out.push((path, meta.modified().unwrap_or(SystemTime::UNIX_EPOCH)));
        }
    }
}

fn snapshot() -> Vec<(PathBuf, SystemTime)> {
    let mut all = Vec::new();
    sources(&root().join(WATCHED), &mut all);
    all.sort();
    all
}

/// The law-name prefix a changed source affects ("" for all).
fn affected(path: &Path) -> &'static str {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    AFFECTS.iter().find(|(file, _)| name.starts_with(file)).map_or("", |&(_, laws)| laws)
}

/// The sources that differ between two snapshots.
fn changed(old: &[(PathBuf, SystemTime)], new: &[(PathBuf, SystemTime)]) -> Vec<PathBuf> {
    let differs = |(p, t): &(PathBuf, SystemTime)| !old.iter().any(|(q, u)| q == p && u == t);
    let removed = old.iter().filter(|(p, _)| !new.iter().any(|(q, _)| q == p));
    new.iter().filter(|e| differs(e)).chain(removed).map(|(p, _)| p.clone()).collect()
}

/// One round: the build line, then the affected laws when it built.
fn round(out: &Path, changes: &[PathBuf]) {
    let start = Instant::now();
    match build(out) {
        Ok(_) => println!("built {} in {} ms", out.display(), start.elapsed().as_millis()),
        Err(e) => return println!("compile error {e} (not built)"),
    }
    let prefixes: Vec<&str> = changes.iter().map(|p| affected(p)).collect();
    let select = |n: &str| prefixes.iter().any(|p| n.starts_with(p));
    // A failing law is reported in the output; the watch goes on.
    let _ = report_matching(&select, out);
}

pub fn command(args: &[String]) -> Result<(), String> {
    let out = out_path(args);
    let mut seen = snapshot();
    round(&out, &seen.iter().map(|(p, _)| p.clone()).collect::<Vec<_>>());
    loop {
        std::thread::sleep(POLL);
        let now = snapshot();
        let changes = changed(&seen, &now);
        if !changes.is_empty() {
            round(&out, &changes);
            seen = now;
        }
    }
}
