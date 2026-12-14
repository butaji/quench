//! Run a fixture under Node and both Quench execution modes.
use std::process::Command;

pub(crate) fn matches_node(file: &str, flags: &[&str]) {
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(file);
    let run = |binary: &str, jit: bool| {
        let mut command = Command::new(binary);
        if !jit && binary != "node" {
            command.arg("--no-jit");
        }
        command
            .args(flags)
            .arg(&fixture)
            .env_remove("NODE_OPTIONS")
            .env("QUENCH_STARTUP_SNAPSHOT", "off")
            .env("QUENCH_COMPILE_CACHE", "")
            .output()
            .unwrap_or_else(|error| panic!("{binary} {file}: {error}"))
    };
    let expected = run("node", false);
    assert!(
        expected.status.success(),
        "{}",
        String::from_utf8_lossy(&expected.stderr)
    );
    for jit in [false, true] {
        let actual = run(env!("CARGO_BIN_EXE_quench"), jit);
        assert_eq!(
            actual.status.code(),
            expected.status.code(),
            "{file} jit={jit}: {}",
            String::from_utf8_lossy(&actual.stderr)
        );
        assert_eq!(actual.stdout, expected.stdout, "{file} jit={jit}");
        assert_eq!(actual.stderr, expected.stderr, "{file} jit={jit}");
    }
}
