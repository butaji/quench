//! `qx watch [-o OUT]`: the dev loop. Each edit gives its laws' results, one line each, as they
//! finish. A Lua program of `tests/lua` (or its `.expected`) runs alone under OUT. A QuenchCode
//! source read from disk rebuilds OUT (only its image, when it is the Lua compiler's or the library's) and runs the
//! laws it can affect. A Rust source, or a QuenchCode source rustc compiles in (the bootstrap's
//! dep-info lists it), first rebuilds this `qx` and the bootstrap incrementally, then the new `qx`
//! takes the round over.

use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use super::build::{loop_qx, rebuild_self};
use super::laws::report_matching;
use super::quench::{bootstrap, build, out_path};
use super::session::{GEN_PATH, root};
use ql::qc::native::STDLIB_PATHS;
use ql::qc::mix::lua_tests::CORPUS_DIR;

/// The trees watched under the crate root, and the extensions of their sources.
const TREES: &[&str] = &["qc", "src", "qc-macro/src", "qx/src", "tests"];
const EXTENSIONS: &[&str] = &["qc", "rs", "lua", "expected"];
/// Prefix for Lua program laws.
const PROGRAM_LAWS: &str = "lua/";
/// How often the sources' modification times are read.
const POLL: Duration = Duration::from_millis(100);
/// What the new `qx` is told after a rebuild: the round's changes, rustc already run.
const BUILT: &str = "--built";

/// The laws every Rust law module names.
const RUST_LAWS: &[&str] = &["mix/", "algebra/", "state/", "axioms/"];
/// Which laws a change can affect, by its path's prefix under the crate root (the first row that
/// matches); a path matching no row affects every law.
const AFFECTS: &[(&str, &[&str])] = &[
    ("qc/lua-interp", &["mix/"]),
    ("qc/gen/lua-compiler", &[PROGRAM_LAWS, "jones/", "differential/"]),
    ("qc/qc-interp", &["mix/", "axioms/"]),
    ("qc/interp-core", &["mix/", "axioms/"]),
    ("qc/mix", RUST_LAWS),
    ("qc/block", RUST_LAWS),
    ("qc/fold", RUST_LAWS),
    ("src/qc/mix", &["mix/"]),
    ("src/qc/algebra", &["algebra/", "state/", "axioms/"]),
    ("qc/lib/", &[PROGRAM_LAWS]),
    ("src/lib/", &[PROGRAM_LAWS]),
    ("src/lua/", &[PROGRAM_LAWS]),
    ("qx/", &[]),
];

/// What a change needs before its laws run.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Need {
    /// A Lua program: its own law, under OUT as it is.
    Nothing,
    /// A source read from disk: OUT rebuilt (up to date unless the Lua compiler changed).
    Image,
    /// A rustc input: `qx` and the bootstrap rebuilt, then OUT.
    Rustc,
}

type Snapshot = Vec<(PathBuf, SystemTime)>;

/// Every source under `dir` with its modification time.
fn sources(dir: &Path, out: &mut Snapshot) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else { continue };
        if meta.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|x| EXTENSIONS.iter().any(|e| x == *e)) {
            out.push((path, meta.modified().unwrap_or(SystemTime::UNIX_EPOCH)));
        }
    }
}

fn snapshot() -> Snapshot {
    let mut all = Vec::new();
    TREES.iter().for_each(|t| sources(&root().join(t), &mut all));
    all.sort();
    all
}

/// The sources that differ between two snapshots, relative to the crate root.
fn changed(old: &Snapshot, new: &Snapshot) -> Vec<String> {
    let base = root();
    let rel = |p: &PathBuf| p.strip_prefix(base).unwrap_or(p).to_string_lossy().into_owned();
    let (mut changes, mut removed) = (Vec::new(), Vec::new());
    let (mut old_at, mut new_at) = (0, 0);
    while old_at < old.len() && new_at < new.len() {
        let (old_path, old_time) = &old[old_at];
        let (new_path, new_time) = &new[new_at];
        if old_path == new_path {
            if old_time != new_time {
                changes.push(rel(new_path));
            }
            old_at += 1;
            new_at += 1;
        } else if old_path < new_path {
            removed.push(rel(old_path));
            old_at += 1;
        } else {
            changes.push(rel(new_path));
            new_at += 1;
        }
    }
    changes.extend(new[new_at..].iter().map(|(path, _)| rel(path)));
    removed.extend(old[old_at..].iter().map(|(path, _)| rel(path)));
    changes.extend(removed);
    changes
}

#[cfg(test)]
mod tests {
    use super::{Snapshot, changed};
    use std::path::PathBuf;
    use std::time::{Duration, SystemTime};

    fn snapshot(entries: &[(&str, u64)]) -> Snapshot {
        entries
            .iter()
            .map(|(path, seconds)| {
                (PathBuf::from(path), SystemTime::UNIX_EPOCH + Duration::from_secs(*seconds))
            })
            .collect()
    }

    fn paths(paths: &[&str]) -> Vec<String> {
        paths.iter().map(|path| (*path).to_owned()).collect()
    }

    #[test]
    fn snapshot_diff_preserves_add_modify_remove_order() {
        let old = snapshot(&[("a.lua", 1), ("b.lua", 2), ("d.lua", 4)]);
        let new = snapshot(&[("a.lua", 1), ("b.lua", 3), ("c.lua", 3)]);
        assert_eq!(changed(&old, &new), paths(&["b.lua", "c.lua", "d.lua"]));
    }

    #[test]
    fn identical_snapshots_have_no_changes() {
        let files = snapshot(&[("a.lua", 1), ("b.lua", 2)]);
        assert!(changed(&files, &files).is_empty());
    }

    #[test]
    fn empty_snapshots_report_all_additions_then_removals() {
        let files = snapshot(&[("a.lua", 1), ("b.lua", 2)]);
        assert_eq!(changed(&Snapshot::new(), &files), paths(&["a.lua", "b.lua"]));
        assert_eq!(changed(&files, &Snapshot::new()), paths(&["a.lua", "b.lua"]));
    }

    #[test]
    fn interleaved_removals_follow_additions_and_modifications() {
        let old = snapshot(&[("a.lua", 1), ("c.lua", 3), ("e.lua", 5), ("g.lua", 7)]);
        let new = snapshot(&[("b.lua", 2), ("c.lua", 4), ("d.lua", 4), ("f.lua", 6)]);
        assert_eq!(changed(&old, &new), paths(&["b.lua", "c.lua", "d.lua", "f.lua", "a.lua", "e.lua", "g.lua"]));
    }

    #[test]
    fn modified_and_added_paths_precede_removed_paths() {
        let old = snapshot(&[("a.lua", 1), ("b.lua", 2), ("c.lua", 3)]);
        let new = snapshot(&[("a.lua", 1), ("b.lua", 4), ("d.lua", 4)]);
        assert_eq!(changed(&old, &new), paths(&["b.lua", "d.lua", "c.lua"]));
    }
}

/// The non-Rust files rustc compiles in: the bootstrap's dep-info, less the generated Lua compiler's and
/// the standard library's sources and the seed, which OUT's image and the session read from disk.
fn compiled_in() -> Vec<String> {
    let deps = bootstrap().and_then(|b| std::fs::read_to_string(b.with_extension("d")).map_err(|e| e.to_string()));
    let prefix = format!("{}/", root().display());
    let rel = |d: &str| d.strip_prefix(&prefix).map(str::to_string);
    deps.unwrap_or_default().split_whitespace().filter_map(rel).filter(|d| d != ql::qc::boot::SEED_PATH && d != GEN_PATH && !STDLIB_PATHS.contains(&d.as_str())).collect()
}

fn need(path: &str, compiled_in: &[String]) -> Need {
    match () {
        _ if path.starts_with(CORPUS_DIR) => Need::Nothing,
        _ if path.ends_with(".rs") || compiled_in.iter().any(|d| d == path) => Need::Rustc,
        _ => Need::Image,
    }
}

/// The law names (a prefix ending in `/`, or a whole name) a change affects.
fn affected(path: &str) -> Vec<String> {
    if let Some(program) = path.strip_prefix(CORPUS_DIR) {
        let stem = Path::new(program).file_stem().unwrap_or_default().to_string_lossy();
        return vec![format!("{PROGRAM_LAWS}{stem}")];
    }
    let row = AFFECTS.iter().find(|(p, _)| path.starts_with(p));
    row.map_or_else(|| vec![String::new()], |(_, laws)| laws.iter().map(|l| l.to_string()).collect())
}

fn selects(pattern: &str, law: &str) -> bool {
    if pattern.is_empty() || pattern.ends_with('/') { law.starts_with(pattern) } else { law == pattern }
}

/// Rebuilds `qx` and the bootstrap, then replaces this process with the new `qx`, which runs the
/// rest of the round. Returns only when the rebuild failed (after its line).
fn rustc(args: &[String], changes: &[String]) {
    let start = Instant::now();
    if let Err(e) = rebuild_self() {
        let first = e.lines().find(|l| l.starts_with("error")).unwrap_or("rustc failed");
        return println!("rustc failed in {} ms: {first}", start.elapsed().as_millis());
    }
    println!("rustc {} ms", start.elapsed().as_millis());
    let next = match loop_qx() {
        Ok(p) => p,
        Err(e) => return println!("qx: {e}"),
    };
    let e = std::process::Command::new(next).arg("watch").args(args).arg(BUILT).args(changes).exec();
    println!("qx: {e}");
}

/// The image step: OUT rebuilt when its inputs changed; false when it did not build.
fn image(out: &Path) -> bool {
    let start = Instant::now();
    match build(out) {
        Ok(true) => println!("built {} in {} ms", out.display(), start.elapsed().as_millis()),
        Ok(false) => {}
        Err(e) => println!("compile error {} (not built)", e.lines().next().unwrap_or_default()),
    }
    out.exists()
}

/// One round over `changes` (rustc already run when `built`): the steps they need, then the
/// laws they affect.
fn round(args: &[String], out: &Path, changes: &[String], built: bool) {
    let deps = compiled_in();
    let need = changes.iter().map(|p| need(p, &deps)).max().unwrap_or(Need::Nothing);
    if need == Need::Rustc && !built {
        return rustc(args, changes);
    }
    if need >= Need::Image && !image(out) {
        return;
    }
    let patterns: Vec<String> = changes.iter().flat_map(|p| affected(p)).collect();
    if patterns.is_empty() {
        return println!("no laws affected");
    }
    // A failing law is reported in the output; the watch goes on.
    let _ = report_matching(&|law| patterns.iter().any(|p| selects(p, law)), out);
}

pub fn command(args: &[String]) -> Result<(), String> {
    let (args, built) = match args.iter().position(|a| a == BUILT) {
        Some(i) => (&args[..i], Some(&args[i + 1..])),
        None => (args, None),
    };
    let out = out_path(args);
    let mut seen = snapshot();
    let all: Vec<String> = changed(&Vec::new(), &seen);
    round(args, &out, built.unwrap_or(&all), built.is_some());
    loop {
        std::thread::sleep(POLL);
        let now = snapshot();
        let changes = changed(&seen, &now);
        if !changes.is_empty() {
            round(args, &out, &changes, false);
            seen = now;
        }
    }
}
