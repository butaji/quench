//! Node child-process conformance tests: commonjs namespaces.

use super::*;
regression!(commonjs_namespace_static_prefix_uses_syntax_and_matches_node);
regression!(commonjs_namespace_follows_static_require_reexports_and_cycles);
regression!(public_commonjs_wrappers_have_five_parameters_and_no_internal_bindings);

#[test]
fn native_commonjs_realm_reuses_canonical_private_util_binding() {
    // This host bootstrap adapter is intentionally not a require-able Node module.
    let mut command = Command::new(env!("CARGO_BIN_EXE_run-parallel"));
    command.args([
        "--no-warnings",
        "--expose-internals",
        "-e",
        include_str!("../../node-tests/test-native-realm-private-binding.js"),
    ]);
    command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
    let observation =
        quench_node_test::case_process::observe_command(command, Duration::from_secs(15)).unwrap();
    assert!(!observation.timed_out);
    assert_eq!(
        observation.exit_code,
        Some(0),
        "{}",
        String::from_utf8_lossy(&observation.stderr)
    );
    assert!(observation.stderr.is_empty());
    assert_eq!(observation.stdout, b"native-realm-binding-identity-ok\n");
}
