//! Argument and local initialization survive activation reuse and collection.
use std::process::{Command, Output};

fn run(binary: &str, jit: bool) -> Output {
    let mut command = Command::new(binary);
    if !jit && binary != "node" {
        command.arg("--no-jit");
    }
    command
        .arg("--expose-gc")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/activation_parameters.cjs"
        ))
        .env_remove("NODE_OPTIONS")
        .env("QUENCH_STARTUP_SNAPSHOT", "off")
        .env("QUENCH_COMPILE_CACHE", "")
        .output()
        .expect("run the activation parameter oracle")
}

#[path = "support/node_both_modes.rs"]
mod node_both_modes;

#[test]
fn activation_parameters_matches_node_in_both_modes() {
    node_both_modes::assert_matches_node_in_both_modes(run);
}
