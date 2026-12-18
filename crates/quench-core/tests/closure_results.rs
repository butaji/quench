//! Closures made at run time and held in globals are applied the same way on every run mode: the
//! cached words run, the uncached words run, and the reference term path.

use std::path::{Path, PathBuf};
use std::process::Command;

const QC: &str = env!("CARGO_BIN_EXE_quench-qc");

/// (program, the printed result): each closure is applied, so the result is data.
const CASES: &[(&str, &str)] = &[
    ("(define g ((fn (k) (fn (x) (+ x k))) 1)) (g 5)", "6"),
    ("(define adders (map (fn (k) (fn (x) (+ x k))) (list 1 2 3))) (map (fn (f) (f 1)) adders)", "(2 3 4)"),
    ("(define a (list (fn (x) x) (fn (x) (+ x 1)))) (fold (fn (acc f) (+ acc (f 1))) 0 a)", "3"),
    ("(map (fn (f) (f 1)) (map (fn (k) (fn (x) (+ x k))) (list 1 2 3)))", "(2 3 4)"),
];

fn run(program: &Path, env: &[(&str, &str)]) -> String {
    let mut cmd = Command::new(QC);
    cmd.arg(program).env_remove("QUENCH_DEV").env_remove("QUENCH_CORE_WORDS");
    for (k, v) in env {
        cmd.env(k, v);
    }
    let out = cmd.output().expect("quench-qc runs");
    assert!(out.status.success(), "quench-qc failed: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

fn scratch() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("quench-closure-results-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("scratch directory");
    dir
}

#[test]
fn closures_applied_from_globals_agree_on_every_mode() {
    let root = scratch();
    let cache = root.join("cache");
    let cache_dir = cache.to_str().expect("utf-8 path");
    for (i, (src, expected)) in CASES.iter().enumerate() {
        let program = root.join(format!("case{i}.qc"));
        std::fs::write(&program, src).expect("program");
        let modes: [&[(&str, &str)]; 3] = [
            &[("QUENCH_LIBRARY_CACHE", "off")],
            &[("QUENCH_CORE_WORDS", "1"), ("QUENCH_LIBRARY_CACHE", cache_dir)],
            &[("QUENCH_DEV", "pe-eval"), ("QUENCH_LIBRARY_CACHE", "off")],
        ];
        for env in modes {
            assert_eq!(run(&program, env), *expected, "{src} under {env:?}");
        }
        // A second words run hits the residual cache the first one stored.
        let hit = [("QUENCH_CORE_WORDS", "1"), ("QUENCH_LIBRARY_CACHE", cache_dir)];
        assert_eq!(run(&program, &hit), *expected, "{src} on a cache hit");
    }
}
