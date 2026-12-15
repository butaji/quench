//! Run a fixture under Node and both Quench execution modes.
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// The path of a file under `tests/fixtures`.
pub(crate) fn fixture(file: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(file)
}

/// Runs `program` under `binary` with the oracle environment. Quench runs without the JIT unless `jit`.
pub(crate) fn run_oracle(binary: &str, jit: bool, flags: &[&str], program: &Path) -> Output {
    let mut command = Command::new(binary);
    if !jit && binary != "node" {
        command.arg("--no-jit");
    }
    command
        .args(flags)
        .arg(program)
        .env_remove("NODE_OPTIONS")
        .env("QUENCH_STARTUP_SNAPSHOT", "off")
        .env("QUENCH_COMPILE_CACHE", "")
        .output()
        .unwrap_or_else(|error| panic!("{binary} {}: {error}", program.display()))
}

/// Quench's run matches Node's in status, stderr and every stdout line.
pub(crate) fn assert_matches_oracle(expected: &Output, actual: &Output, jit: bool) {
    assert_eq!(
        actual.status.code(),
        expected.status.code(),
        "jit={jit}: {}",
        String::from_utf8_lossy(&actual.stderr)
    );
    assert_eq!(actual.stderr, expected.stderr, "jit={jit}");
    let expected_output = std::str::from_utf8(&expected.stdout).unwrap();
    let actual_output = std::str::from_utf8(&actual.stdout).unwrap();
    assert_eq!(
        actual_output.lines().count(),
        expected_output.lines().count(),
        "jit={jit}"
    );
    let differences: Vec<_> = actual_output
        .lines()
        .zip(expected_output.lines())
        .filter(|&(actual, expected)| actual != expected)
        .map(|(actual, expected)| format!("expected {expected}\nactual   {actual}"))
        .collect();
    assert!(
        differences.is_empty(),
        "jit={jit}\n{}",
        differences.join("\n")
    );
}

pub(crate) fn matches_node(file: &str, flags: &[&str]) {
    let program = fixture(file);
    let expected = run_oracle("node", false, flags, &program);
    assert!(
        expected.status.success(),
        "{}",
        String::from_utf8_lossy(&expected.stderr)
    );
    for jit in [false, true] {
        let actual = run_oracle(env!("CARGO_BIN_EXE_quench"), jit, flags, &program);
        assert_matches_oracle(&expected, &actual, jit);
        assert_eq!(actual.stdout, expected.stdout, "{file} jit={jit}");
    }
}
