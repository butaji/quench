//! Platform filesystem and report settings match the local Node oracle.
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
            "/tests/fixtures/platform_fs_report.cjs"
        ))
        .env_remove("NODE_OPTIONS")
        .env("QUENCH_STARTUP_SNAPSHOT", "off")
        .env("QUENCH_COMPILE_CACHE", "")
        .output()
        .expect("run the platform filesystem/report oracle")
}

#[path = "support/node_both_modes.rs"]
mod node_both_modes;

#[test]
fn platform_fs_report_matches_node_in_both_modes() {
    node_both_modes::assert_matches_node_in_both_modes(run);
}
