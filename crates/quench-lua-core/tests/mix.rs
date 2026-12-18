//! The Futamura path (`QUENCH_DEV=mix-interp` and `QUENCH_DEV=mix`) runs each `tests/cases/mix_*.lua`
//! fixture and must print exactly its `.expected` output, the same as the normal path does.

use std::path::{Path, PathBuf};
use std::process::Command;

fn fixtures() -> Vec<PathBuf> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/cases");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .expect("tests/cases")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "lua") && p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("mix_")))
        .collect();
    files.sort();
    files
}

fn run_mode(lua: &Path, dev: &str) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_quench-lua-core"))
        .arg(lua)
        .env("QUENCH_DEV", dev)
        .output()
        .expect("run quench-lua-core");
    assert!(out.status.success(), "{dev} {}: {}", lua.display(), String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).expect("utf-8 output")
}

fn assert_fixtures(dev: &str) {
    let mut failures = Vec::new();
    for lua in fixtures() {
        let expected = std::fs::read_to_string(lua.with_extension("expected")).expect("expected output");
        let got = run_mode(&lua, dev);
        if got != expected {
            failures.push(format!("{dev} {}: got {got:?}, expected {expected:?}", lua.display()));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn mix_interp_matches_expected_output() {
    assert_fixtures("mix-interp");
}

#[test]
#[ignore = "needs polyvariant BTA (TOD-2884)"]
fn mix_residual_matches_expected_output() {
    assert_fixtures("mix");
}
