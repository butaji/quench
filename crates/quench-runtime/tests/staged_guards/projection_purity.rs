//! The projection-purity guard (PROJ-3): the staged rows and the typed IR are the specializer's
//! functions of the program and the division alone, so every projection of them is
//! deterministic. Neither observes the host: no clock, environment, process, file system or
//! network, and no process-global mutable state (`static mut`, a global lock, a thread-local)
//! through which two specializations could communicate. The host's effects belong to the
//! imperative edge (the VM and the host modules), which hands the core proved values.
//!
//! The trees are clean, so the guard has no debt: any hazard in their production code fails.

use std::path::{Path, PathBuf};

/// The pure trees, relative to this crate's `src`: a file, or a directory scanned whole.
const PURE_TREES: &[&str] = &["staged.rs", "staged", "typed_ir.rs", "typed_ir"];

/// The spellings of a host observation or of process-global mutable state.
const HAZARDS: &[&str] = &[
    "std::time",
    "Instant::now",
    "SystemTime",
    "std::env",
    "std::process",
    "std::fs",
    "std::net",
    "static mut",
    "thread_local!",
    "Mutex<",
    "RwLock<",
];

/// Whether `path` is test code: a `tests` or `*_tests` module file or directory.
fn is_test_code(path: &Path) -> bool {
    path.iter().filter_map(|part| part.to_str()).any(|part| {
        let stem = part.strip_suffix(".rs").unwrap_or(part);
        stem == "tests" || stem.ends_with("_tests")
    })
}

/// The production `.rs` files under `root`, a file or a directory.
fn production_files(root: PathBuf) -> Vec<PathBuf> {
    if root.is_file() {
        return vec![root];
    }
    let mut files = Vec::new();
    let mut pending = vec![root];
    while let Some(directory) = pending.pop() {
        for entry in std::fs::read_dir(&directory).expect("a pure tree is readable") {
            let path = entry.expect("a directory entry").path();
            if path.is_dir() {
                pending.push(path);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                files.push(path);
            }
        }
    }
    files
}

/// Each `file:line: text` of `code` (at `path`) that spells a hazard outside a comment.
fn hazards_in(path: &Path, code: &str) -> Vec<String> {
    code.lines()
        .enumerate()
        .filter(|(_, line)| !line.trim_start().starts_with("//"))
        .filter(|(_, line)| HAZARDS.iter().any(|hazard| line.contains(hazard)))
        .map(|(index, line)| format!("{}:{}: {}", path.display(), index + 1, line.trim()))
        .collect()
}

#[test]
fn staged_rows_and_the_typed_ir_observe_no_host() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let found: Vec<String> = PURE_TREES
        .iter()
        .flat_map(|tree| production_files(src.join(tree)))
        .filter(|path| !is_test_code(path))
        .flat_map(|path| {
            let code = std::fs::read_to_string(&path).expect("a source file is readable");
            hazards_in(&path, &code)
        })
        .collect();
    assert!(
        found.is_empty(),
        "the pure core observes the host; move the effect to the imperative edge:\n{}",
        found.join("\n")
    );
}

#[test]
fn a_hazard_outside_a_comment_is_found() {
    let code = "fn f() {}\n// std::env is named in prose\nlet t = std::time::Instant::now();\n";
    assert_eq!(hazards_in(Path::new("x.rs"), code).len(), 1);
}
