//! Run the native crypto module through its real CommonJS and stream dependencies.
use std::path::PathBuf;

#[path = "support/node_both_modes.rs"]
mod node_both_modes;

struct Fixture(PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// The public-hash oracle as a CommonJS program printing what it observes of `node:crypto`.
fn oracle_program() -> Fixture {
    let source = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/crypto_hash_public_oracle.js"
    ))
    .unwrap();
    let fixture = Fixture(
        std::env::temp_dir().join(format!("quench-crypto-module-{}.cjs", std::process::id())),
    );
    std::fs::write(
        &fixture.0,
        format!("const exercise = {source};\nconsole.log(exercise(require('node:crypto')));\n"),
    )
    .unwrap();
    fixture
}

#[test]
fn crypto_hash_module_matches_node_in_both_modes() {
    let fixture = oracle_program();
    let expected = node_both_modes::run_oracle("node", false, &[], &fixture.0);
    assert!(
        expected.status.success(),
        "{}",
        String::from_utf8_lossy(&expected.stderr)
    );
    for jit in [false, true] {
        let actual =
            node_both_modes::run_oracle(env!("CARGO_BIN_EXE_quench"), jit, &[], &fixture.0);
        node_both_modes::assert_matches_oracle(&expected, &actual, jit);
    }
}
