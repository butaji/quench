//! Link the standalone interpreter with the runtime layout used by the combined CLI.
#[path = "../cli_layout.rs"]
mod cli_layout;
#[path = "../link_layout.rs"]
mod link_layout;

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    cli_layout::link("quench-lua", |name| root.join(name));
}
