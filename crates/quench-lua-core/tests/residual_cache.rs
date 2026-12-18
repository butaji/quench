//! A residual cache hit runs the same program as the partial evaluator's residual: the program
//! makes closures at run time, and its output after a hit matches a run with the cache off.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::SystemTime;

const LUA: &str = env!("CARGO_BIN_EXE_quench-lua-core");
/// Closures made at run time: `compose` and `adder` return closures the program then calls.
const PROGRAM: &str = "local function compose(f, g) return function(x) return f(g(x)) end end
local function adder(k) return function(x) return x + k end end
local v = compose(function(y) return y * 2 end, function(z) return z + 1 end)(10)
v = adder(1)(v); v = adder(2)(v); v = adder(3)(v)
print(v)";

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("quench-residual-run-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch directory");
    dir
}

fn run(program: &Path, cache: &str) -> String {
    let out = Command::new(LUA)
        .arg(program)
        .env("QUENCH_CORE_WORDS", "1")
        .env("QUENCH_LIBRARY_CACHE", cache)
        .env_remove("QUENCH_DEV")
        .output()
        .expect("quench-lua-core runs");
    assert!(out.status.success(), "quench-lua-core failed: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

fn snapshot_files(cache: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(cache)
        .expect("cache directory")
        .map(|e| e.expect("cache entry").path())
        .filter(|p| p.to_string_lossy().ends_with(".snapshot.img"))
        .collect()
}

fn modified(file: &Path) -> SystemTime {
    std::fs::metadata(file).and_then(|m| m.modified()).expect("file time")
}

#[test]
fn a_residual_hit_runs_the_same_program_as_the_partial_evaluator() {
    let root = scratch("hit");
    let program = root.join("closures.lua");
    std::fs::write(&program, PROGRAM).expect("program");
    let cache = root.join("cache");
    let cache_dir = cache.to_str().expect("utf-8 path");
    let uncached = run(&program, "off");
    assert_eq!(uncached, "28");

    let library_built = run(&program, cache_dir);
    assert!(snapshot_files(&cache).is_empty(), "the run that builds the library records nothing");

    let stored = run(&program, cache_dir);
    let files = snapshot_files(&cache);
    assert_eq!(files.len(), 1, "the first run with the library cached stores the snapshot");
    let stored_at = modified(&files[0]);

    let hit = run(&program, cache_dir);
    assert_eq!(snapshot_files(&cache), files, "a hit stores nothing new");
    assert_eq!(modified(&files[0]), stored_at, "a hit does not rewrite the snapshot");
    assert_eq!(library_built, uncached);
    assert_eq!(stored, uncached);
    assert_eq!(hit, uncached, "the restored snapshot runs as the partial evaluator's residual does");
}
