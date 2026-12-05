//! Build configuration derived from the compilation target and profile.

use std::{
    env,
    path::{Path, PathBuf},
};

#[path = "build_shared.rs"]
mod shared;
use shared::{FNV_OFFSET, lane_cfgs, mix, mix_file, rustc_version, source_files};

/// Names this build: the runtime's source files, the compiler that built it and what it built
/// for. Ahead images are machine code for one build's layouts and helper addresses, so an image
/// from another build is rejected (`AheadImages::from_bytes`).
fn build_id(sources: &[PathBuf]) -> u64 {
    let mut hash = sources.iter().fold(FNV_OFFSET, |hash, path| mix_file(hash, path));
    for variable in ["TARGET", "OPT_LEVEL", "PROFILE"] {
        hash = mix(hash, env::var(variable).unwrap_or_default().as_bytes());
    }
    mix(hash, &rustc_version())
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
    println!("cargo::rerun-if-changed=build_shared.rs");
    lane_cfgs();
}
