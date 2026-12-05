//! Build configuration derived from the compilation target and profile.

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

#[path = "build_config.rs"]
mod build_config;
use build_config::{FNV_OFFSET, lane_cfgs, mix, source_files};

/// Names this build: the runtime's source files, the compiler that built it and what it built
/// for. Ahead images are machine code for one build's layouts and helper addresses, so an image
/// from another build is rejected (`AheadImages::from_bytes`).
fn build_id(sources: &[PathBuf]) -> u64 {
    let rustc = Command::new(env::var_os("RUSTC").unwrap_or_default())
        .arg("-vV")
        .output()
        .map(|output| output.stdout)
        .unwrap_or_default();
    let mut hash = FNV_OFFSET;
    for path in sources {
        hash = mix(hash, path.as_os_str().as_encoded_bytes());
        hash = mix(hash, &fs::read(path).unwrap_or_default());
    }
    for variable in ["TARGET", "OPT_LEVEL", "PROFILE"] {
        hash = mix(hash, env::var(variable).unwrap_or_default().as_bytes());
    }
    mix(hash, &rustc)
}

fn main() {
    // Per file, not `src`: cargo would watch the test files under a directory too.
    let sources = source_files(Path::new("src"));
    for path in &sources {
        println!("cargo::rerun-if-changed={}", path.display());
    }
    let id = build_id(&sources);
    // The engine's ahead-image build ID, which the engine sources the library tests mount read
    // (`quench-runtime-engine/build.rs` names it in the engine's own builds).
    println!("cargo::rustc-env=QUENCH_ENGINE_BUILD_ID={id:016x}");
    // Names this compilation as the core's: its library tests mount the layer crates' sources as
    // modules (`src/lib.rs`), which read this cfg where a crate root and a module must differ.
    println!("cargo::rustc-cfg=quench_runtime_core");
    println!("cargo::rerun-if-changed=build_config.rs");
    lane_cfgs();
}
