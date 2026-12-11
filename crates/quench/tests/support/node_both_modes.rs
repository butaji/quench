//! The quench run of a fixture must match node in both JIT modes.

use std::process::Output;

pub(crate) fn assert_matches_node_in_both_modes(run: fn(&str, bool) -> Output) {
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
            "jit={jit}: {}",
            String::from_utf8_lossy(&actual.stderr)
        );
        assert_eq!(actual.stdout, expected.stdout, "jit={jit}");
        assert_eq!(actual.stderr, expected.stderr, "jit={jit}");
    }
}
