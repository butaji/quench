//! Node child-process conformance tests: runtime policy.

use super::*;

node_test! { prepared_native_callbacks_match_node, "test-prepared-native-callbacks.js", &["--expose-gc"] }

node_test! { node_compatibility_version_follows_bundled_library_target, "test-node-compatibility-version.js" }

#[test]
fn native_sdk_dom_exception_and_quota_preserve_private_reflection_and_cause() {
    compare_node_file_source_with_args(
        include_str!("../../node-tests/test-crypto-native-sdk-dom-reflection.js"),
        &["--no-warnings", "--expose-internals"],
    );
}

node_test! { native_private_symbol_table_has_all_sdk_keys_and_private_semantics, "test-native-private-symbol-table.js", &["--no-warnings", "--expose-internals"] }
