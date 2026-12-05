//! The core's build configuration (`quench-runtime/build_shared.rs`) for this layer: lane tail
//! calls and the profiled cfg must agree with the core's, since both compile the same lane code.
use std::env;
use std::path::Path;

#[path = "../quench-runtime/build_shared.rs"]
mod shared;
use shared::{FNV_OFFSET, lane_cfgs, mix, mix_file, rustc_version, sibling_calls, source_files};

/// Names this build of the engine and the core under it: ahead images are machine code for one
/// build's layouts and helper addresses, and the engine emits and loads them, so an edit to
/// either crate is another build (`AHEAD_BUILD_ID`). The core's files are watched here too: an
/// edit to the core alone rebuilds the engine, whose ID must change with it.
fn build_id() -> u64 {
    let mut hash = FNV_OFFSET;
    for root in ["src", "../quench-runtime/src"] {
        for path in source_files(Path::new(root)) {
            println!("cargo::rerun-if-changed={}", path.display());
            hash = mix_file(hash, &path);
        }
    }
    // An image's ABI: the source, the target and the lane call convention. Profiles only choose
    // code generation, so a host compiler and a static image's cold support built with different
    // profiles share the ID when they select the same convention (M1B-3B: `aot-compact`).
    hash = mix(hash, env::var("TARGET").unwrap_or_default().as_bytes());
    let convention: &[u8] = if sibling_calls() {
        b"tail-calls"
    } else {
        b"plain-calls"
    };
    hash = mix(hash, convention);
    mix(hash, &rustc_version())
}

fn main() {
    println!("cargo::rerun-if-changed=../quench-runtime/build_shared.rs");
    println!(
        "cargo::rustc-env=QUENCH_ENGINE_BUILD_ID={:016x}",
        build_id()
    );
    lane_cfgs();
}
