//! `QUENCH_DEV=qc-live` reads the DSL from `QUENCH_QC_DIR` at start: an edit there shows in the next
//! run, however warm the library cache was, and a module the manifest lists needs no rebuild.

use std::path::{Path, PathBuf};
use std::process::Command;

const QC: &str = env!("CARGO_BIN_EXE_quench-qc");
const NOT_ORIGINAL: &str = "(define not (fn (x) (if x false true)))";
const NOT_EDITED: &str = "(define not (fn (x) (if x true false)))";
const PROBE_MANIFEST_LINE: &str = "test tests/live-probe";

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("quench-qc-live-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch directory");
    dir
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).expect("copy target");
    for entry in std::fs::read_dir(from).expect("dsl directory") {
        let entry = entry.expect("dsl entry");
        let target = to.join(entry.file_name());
        if entry.file_type().expect("file type").is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).expect("copy module");
        }
    }
}

fn run(args: &[&str], live: Option<&Path>, cache: &Path) -> String {
    let mut cmd = Command::new(QC);
    cmd.args(args).env("QUENCH_LIBRARY_CACHE", cache).env_remove("QUENCH_DEV").env_remove("QUENCH_QC_DIR");
    if let Some(dir) = live {
        cmd.env("QUENCH_DEV", "qc-live").env("QUENCH_QC_DIR", dir);
    }
    let out = cmd.output().expect("quench-qc runs");
    assert!(out.status.success(), "quench-qc {args:?} failed: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

#[test]
fn an_edit_in_the_live_dsl_shows_and_the_built_in_copy_stays() {
    let root = scratch("edit");
    let dsl = root.join("dsl");
    copy_dir(&Path::new(env!("CARGO_MANIFEST_DIR")).join("dsl"), &dsl);
    let cache = root.join("cache");
    let program = root.join("not.qc");
    std::fs::write(&program, "(not true)").expect("program");
    let prelude = dsl.join("prelude.qc");
    let original = std::fs::read_to_string(&prelude).expect("prelude");
    assert!(original.contains(NOT_ORIGINAL), "prelude.qc has the `not` this test edits");

    let built_in = run(&[program.to_str().expect("utf-8 path")], None, &cache);
    assert_eq!(run(&[program.to_str().expect("utf-8 path")], Some(&dsl), &cache), built_in);

    std::fs::write(&prelude, original.replace(NOT_ORIGINAL, NOT_EDITED)).expect("edit");
    let edited = run(&[program.to_str().expect("utf-8 path")], Some(&dsl), &cache);
    assert_ne!(edited, built_in, "the edited `not` shows in the live run");
    assert_eq!(run(&[program.to_str().expect("utf-8 path")], None, &cache), built_in, "the built-in copy is unchanged");

    std::fs::write(&prelude, &original).expect("restore");
    assert_eq!(run(&[program.to_str().expect("utf-8 path")], Some(&dsl), &cache), built_in);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_test_module_the_manifest_lists_runs_without_a_rebuild() {
    let root = scratch("probe");
    let dsl = root.join("dsl");
    copy_dir(&Path::new(env!("CARGO_MANIFEST_DIR")).join("dsl"), &dsl);
    std::fs::write(dsl.join("tests/live-probe.qc"), "(check 'probe (+ 1 1) 2)\n").expect("probe module");
    let manifest = dsl.join("modules.txt");
    let text = std::fs::read_to_string(&manifest).expect("manifest");
    std::fs::write(&manifest, format!("{text}{PROBE_MANIFEST_LINE}\n")).expect("manifest edit");

    let out = run(&["--test", "live-probe"], Some(&dsl), &root.join("cache"));
    assert!(out.starts_with("tests/live-probe"), "the probe runs: {out}");
    let _ = std::fs::remove_dir_all(&root);
}
