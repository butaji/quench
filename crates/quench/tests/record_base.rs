//! A bound object range survives storage changes, callbacks and collection.
use std::process::{Command, Output};

fn run(binary: &str, jit: bool) -> Output {
    let mut command = Command::new(binary);
    if !jit && binary != "node" {
        command.arg("--no-jit");
    }
    command
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/record_base.cjs"
        ))
        .env_remove("NODE_OPTIONS")
        .env("QUENCH_STARTUP_SNAPSHOT", "off")
        .env("QUENCH_COMPILE_CACHE", "")
        .output()
        .expect("run the record-base oracle")
}

#[path = "support/node_both_modes.rs"]
mod node_both_modes;

#[test]
fn record_base_matches_node_in_both_modes() {
    node_both_modes::assert_matches_node_in_both_modes(run);
}
