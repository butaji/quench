//! The test engines load Node-API addons, so they export the executable's Node-API symbols
//! from the list `quench` links its own executable with.

#[path = "../link_layout.rs"]
mod link_layout;

fn main() {
    let list = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../quench/link/node-api.dynamic-list");
    println!("cargo:rerun-if-changed={}", list.display());
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if os == "linux" && !link_layout::static_runtime() {
        println!(
            "cargo:rustc-link-arg-bins=-Wl,--dynamic-list={}",
            list.display()
        );
    }
}
