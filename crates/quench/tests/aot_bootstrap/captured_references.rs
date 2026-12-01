//! AOT bootstrap tests: captured references.

use super::*;

#[test]
fn captured_reference_errors_preserve_rhs_effects() {
    use std::{fs, process::Command};
    let directory =
        std::env::temp_dir().join(format!("quench captured reference, {}", std::process::id()));
    for extension in ["cjs", "cts", "mjs", "mts"] {
        let entry = write_captured_reference_fixture(&directory.join(extension), extension);
        for jit in [false, true] {
            let mut command = Command::new(env!("CARGO_BIN_EXE_quench"));
            if !jit {
                command.arg("--no-jit");
            }
            let actual = command.arg(&entry).output().unwrap();
            assert!(
                actual.status.success(),
                "{}",
                String::from_utf8_lossy(&actual.stderr)
            );
            assert!(
                actual.stderr.is_empty(),
                "{}",
                String::from_utf8_lossy(&actual.stderr)
            );
            assert_eq!(
                serde_json::from_slice::<serde_json::Value>(&actual.stdout).unwrap(),
                captured_reference_expectation(),
                "{extension} jit={jit}"
            );
        }
    }
    fs::remove_dir_all(directory).unwrap();
}

#[test]
#[ignore = "explicit native specification qualification for captured assignment references"]
fn compile_command_preserves_captured_references() {
    qualify_captured_references("iteration", Some(pinned_support_report()));
}

#[test]
#[ignore = "explicit release specification qualification for captured assignment references"]
fn release_compile_command_preserves_captured_references() {
    qualify_captured_references("release", None);
}
