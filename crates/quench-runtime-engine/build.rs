//! The core's build configuration (`quench-runtime/build_shared.rs`) for this layer: lane tail
//! calls and the profiled cfg must agree with the core's, since both compile the same lane code.
use std::path::Path;
use std::{env, fs, process::Command};

#[path = "../quench-runtime/build_shared.rs"]
mod shared;
use shared::{lane_cfgs, sibling_calls, source_files};

/// FNV-1a parameters of the build ID.
const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

fn mix(hash: u64, bytes: &[u8]) -> u64 {
    bytes.iter().fold(hash, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(FNV_PRIME)
    })
}

/// `hash` mixed with a source file's path and bytes.
fn mix_file(hash: u64, path: &Path) -> u64 {
    let hash = mix(hash, path.as_os_str().as_encoded_bytes());
    mix(hash, &fs::read(path).unwrap_or_default())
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
