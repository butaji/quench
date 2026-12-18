//! The test engines load Node-API addons through the CLI's own loader, so the binaries and tests
//! that link `quench-node` take its unwinder wraps.

#[path = "../unwinder_wraps.rs"]
mod unwinder_wraps;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    // Only the shared worker and the tests run addons; other bins never link `quench-node`, so
    // the wrap symbols would be undefined there.
    unwinder_wraps::emit("bin=run-parallel");
    unwinder_wraps::emit("tests");
}
