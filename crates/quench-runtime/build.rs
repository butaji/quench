//! Build configuration derived from the compilation target and profile.

use std::path::Path;

#[path = "build_config.rs"]
mod build_config;
use build_config::{lane_cfgs, source_files};

fn main() {
    // Per file, not `src`: cargo would watch the test files under a directory too.
    let sources = source_files(Path::new("src"));
    for path in &sources {
        println!("cargo::rerun-if-changed={}", path.display());
    }
    println!("cargo::rerun-if-changed=build_config.rs");
    lane_cfgs();
}
