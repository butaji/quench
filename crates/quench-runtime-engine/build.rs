//! The core's build configuration (`quench-runtime/build_shared.rs`) for this layer: lane tail
//! calls and the profiled cfg must agree with the core's, since both compile the same lane code.
use std::io::Read;
use std::path::Path;
use std::{env, fs, io, process::Command};

#[path = "../build_input.rs"]
mod build_input;
#[path = "../build_mode.rs"]
mod build_mode;
use build_input::BuildInput;

#[path = "../quench-runtime/build_shared.rs"]
mod shared;
use shared::{lane_cfgs, sibling_calls};

// The core's FNV-1a (`quench-runtime/src/fnv.rs`), shared with the runtime's row kinds.
include!("../quench-runtime/src/fnv.rs");

const SOURCE_BUFFER_SIZE: usize = 16 * 1024;
type SourceBuffer = [u8; SOURCE_BUFFER_SIZE];

/// Fold each directory in name order. Watch exactly the inputs mixed into
/// the ABI stamp. An unreadable input must never yield a partial identity.
fn mix_sources(mut hash: u64, directory: &Path, buffer: &mut SourceBuffer) -> io::Result<u64> {
    let mut entries = fs::read_dir(directory)?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<io::Result<Vec<_>>>()?;
    entries.sort_unstable();
    for path in entries {
        if BuildInput::of(&path) != BuildInput::Runtime {
            continue;
        }
        if path.is_dir() {
            hash = mix_sources(hash, &path, buffer)?;
        } else {
            println!("cargo::rerun-if-changed={}", path.display());
            hash = fnv_bytes(hash, path.as_os_str().as_encoded_bytes());
            let mut file = fs::File::open(path)?;
            loop {
                match file.read(buffer) {
                    Ok(0) => break,
                    Ok(n) => hash = fnv_bytes(hash, &buffer[..n]),
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                    Err(error) => return Err(error),
                }
            }
        }
    }
    Ok(hash)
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
fn build_id() -> io::Result<u64> {
    let mut hash = FNV_OFFSET_BASIS;
    let mut buffer = [0u8; SOURCE_BUFFER_SIZE];
    for root in ["src", "../quench-runtime/src", "../quench-layout/src"] {
        hash = mix_sources(hash, Path::new(root), &mut buffer)?;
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
    Ok(fnv_bytes(hash, &rustc_version()))
}

fn main() -> io::Result<()> {
    println!("cargo::rerun-if-changed=../quench-runtime/build_shared.rs");
    // Only linked artifacts need a compatibility stamp. In a metadata
    // check rustc already tracks the source inputs of each crate.
    build_mode::configure();
    if !build_mode::CHECK {
        println!(
            "cargo::rustc-env=QUENCH_ENGINE_BUILD_ID={:016x}",
            build_id()?
        );
    }
    lane_cfgs();
    Ok(())
}
