//! The layer cfgs the compiled tiers share with the core and the lane (`quench-runtime/build_shared.rs`).
#[path = "../quench-runtime/build_shared.rs"]
mod shared;

fn main() {
    println!("cargo::rerun-if-changed=../quench-runtime/build_shared.rs");
    shared::lane_cfgs();
}
