//! Link the standalone interpreter with the runtime layout used by the combined CLI.
#[path = "../cli_layout.rs"]
mod cli_layout;
#[path = "../link_layout.rs"]
mod link_layout;

fn main() {
    cli_layout::project_if_requested();
    println!("cargo::rerun-if-changed=build.rs");
    cli_layout::link::<true>("quench-lua", cli_layout::BinaryInputs::default());
}
