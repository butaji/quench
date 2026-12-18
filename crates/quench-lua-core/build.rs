//! Link the Lua core runner with the Linux executable layout of the other CLIs (`../link_layout.rs`).
#[path = "../cli_layout.rs"]
mod cli_layout;
#[path = "../link_layout.rs"]
mod link_layout;

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    cli_layout::link::<false>("quench-lua-core", cli_layout::BinaryInputs::default());
}
