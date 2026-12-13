//! Build configuration derived from the compilation target and profile.

#[path = "build_shared.rs"]
mod shared;

fn main() {
    println!("cargo::rerun-if-changed=build_shared.rs");
    shared::lane_cfgs();
}
