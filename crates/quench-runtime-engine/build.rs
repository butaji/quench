//! The core's build configuration (`quench-runtime/build.rs`) for this layer: lane tail calls
//! and the profiled cfg must agree with the core's, since both compile the same lane code.
use std::env;
use std::fs;
use std::path::Path;
use std::process::Command;

#[path = "../quench-runtime/build_config.rs"]
mod build_config;
use build_config::{FNV_OFFSET, lane_cfgs, mix, sibling_calls, source_files};

/// Names this build of the engine and the core under it: ahead images are machine code for one
/// build's layouts and helper addresses, and the engine emits and loads them, so an edit to
/// either crate is another build (`AHEAD_BUILD_ID`). The core's files are watched here too: an
/// edit to the core alone rebuilds the engine, whose ID must change with it.
fn build_id() -> u64 {
    let rustc = Command::new(env::var_os("RUSTC").unwrap_or_default())
        .arg("-vV")
        .output()
        .map(|output| output.stdout)
        .unwrap_or_default();
    let mut hash = FNV_OFFSET;
    for root in ["src", "../quench-runtime/src"] {
        for path in source_files(Path::new(root)) {
            println!("cargo::rerun-if-changed={}", path.display());
            hash = mix(hash, path.as_os_str().as_encoded_bytes());
            hash = mix(hash, &fs::read(&path).unwrap_or_default());
        }
    }
    // An image's ABI: the source, the target and the lane call convention. Profiles only choose
    // code generation, so a host compiler and a static image's cold support built with different
    // profiles share the ID when they select the same convention (M1B-3B: `aot-compact`).
    hash = mix(hash, env::var("TARGET").unwrap_or_default().as_bytes());
    hash = mix(
        hash,
        if sibling_calls() {
            b"tail-calls"
        } else {
            b"plain-calls"
        },
    );
    mix(hash, &rustc)
}

fn main() {
    println!("cargo::rerun-if-changed=../quench-runtime/build_config.rs");
    lane_cfgs();
    println!(
        "cargo::rustc-env=QUENCH_ENGINE_BUILD_ID={:016x}",
        build_id()
    );
}
