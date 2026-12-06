//! Build configuration derived from the compilation target and profile.

use std::path::Path;

#[path = "build_shared.rs"]
mod shared;
use shared::{lane_cfgs, source_files};

fn main() {
    // Per file, not `src`: cargo would watch the test files under a directory too.
    for path in source_files(Path::new("src")) {
        println!("cargo::rerun-if-changed={}", path.display());
    }
    println!("cargo::rerun-if-changed=build_shared.rs");
    lane_cfgs();
}
