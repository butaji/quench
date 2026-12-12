//! Emits executable symbol ordering link arguments for `quench-lua`.

#[path = "../link_layout.rs"]
mod link_layout;

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=../link_layout.rs");
    link_layout::link_binaries_from_env();
}
