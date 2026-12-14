//! The core's build configuration (`quench-runtime/build_shared.rs`) for this layer: lane tail
//! calls and the profiled cfg must agree with the core's, since both compile the same lane code.
use std::path::{Path, PathBuf};
use std::{env, fs, process::Command};

#[path = "../quench-runtime/build_shared.rs"]
mod shared;
use shared::{lane_cfgs, sibling_calls};

// The core's FNV-1a (`quench-runtime/src/fnv.rs`), shared with the runtime's row kinds.
include!("../quench-runtime/src/fnv.rs");

/// Whether a source path is a test: a `tests.rs` or `*_tests.rs` file, or anything under a `tests/`
/// or `*_tests/` directory. No build of the runtime's behaviour compiles these in.
fn is_test(path: &Path) -> bool {
    path.components().any(|part| {
        let part = part.as_os_str().to_string_lossy();
        let stem = part.strip_suffix(".rs").unwrap_or(&part);
        stem == "tests" || stem.ends_with("_tests")
    })
}

/// The source files under `directory`, in name order, without the tests.
pub fn source_files(directory: &Path) -> Vec<PathBuf> {
    let mut entries: Vec<_> = fs::read_dir(directory)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| !is_test(path))
        .collect();
    entries.sort();
    entries
        .into_iter()
        .flat_map(|path| {
            if path.is_dir() {
                source_files(&path)
            } else {
                vec![path]
            }
        })
        .collect()
}

/// `hash` mixed with a source file's path and bytes.
fn mix_file(hash: u64, path: &Path) -> u64 {
    let hash = fnv_bytes(hash, path.as_os_str().as_encoded_bytes());
    fnv_bytes(hash, &fs::read(path).unwrap_or_default())
}

/// The compiler's version text (`rustc -vV`), which a build ID names.
fn rustc_version() -> Vec<u8> {
    Command::new(env::var_os("RUSTC").unwrap_or_default())
        .arg("-vV")
        .output()
        .map(|output| output.stdout)
        .unwrap_or_default()
}

/// Names this build of the engine and the core under it: ahead images are machine code for one
/// build's layouts and helper addresses, and the engine emits and loads them, so an edit to
/// either crate is another build (`AHEAD_BUILD_ID`). The core's files are watched here too: an
/// edit to the core alone rebuilds the engine, whose ID must change with it.
fn build_id() -> u64 {
    let mut hash = FNV_OFFSET_BASIS;
    for root in ["src", "../quench-runtime/src"] {
        for path in source_files(Path::new(root)) {
            println!("cargo::rerun-if-changed={}", path.display());
            hash = mix_file(hash, &path);
        }
    }
    // An image's ABI: the source, the target and the lane call convention. Profiles only choose
    // code generation, so a host compiler and a static image's cold support built with different
    // profiles share the ID when they select the same convention (M1B-3B: `aot-compact`).
    hash = fnv_bytes(hash, env::var("TARGET").unwrap_or_default().as_bytes());
    let convention: &[u8] = if sibling_calls() {
        b"tail-calls"
    } else {
        b"plain-calls"
    };
    hash = fnv_bytes(hash, convention);
    fnv_bytes(hash, &rustc_version())
}

fn main() {
    println!("cargo::rerun-if-changed=../quench-runtime/build_shared.rs");
    println!(
        "cargo::rustc-env=QUENCH_ENGINE_BUILD_ID={:016x}",
        build_id()
    );
    println!("cargo::rustc-check-cfg=cfg(quench_check)");
    println!("cargo::rerun-if-env-changed=QUENCH_NO_STENCILS");
    if env::var("QUENCH_NO_STENCILS").as_deref() == Ok("check") {
        println!("cargo::rustc-cfg=quench_check");
    }
    lane_cfgs();
}
