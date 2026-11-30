//! Node child-process conformance tests: runtime policy.

use super::*;

#[test]
fn prepared_native_callbacks_match_node() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-prepared-native-callbacks.js"),
        &["--expose-gc"],
    );
}

#[test]
fn node_compatibility_version_follows_bundled_library_target() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-node-compatibility-version.js"),
        &[],
    );
}

#[test]
fn native_sdk_dom_exception_and_quota_preserve_private_reflection_and_cause() {
    compare_node_file_source_with_args(
        include_str!("../../node-tests/test-crypto-native-sdk-dom-reflection.js"),
        &["--no-warnings", "--expose-internals"],
    );
}

#[test]
fn native_private_symbol_table_has_all_sdk_keys_and_private_semantics() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-native-private-symbol-table.js"),
        &["--no-warnings", "--expose-internals"],
    );
}
