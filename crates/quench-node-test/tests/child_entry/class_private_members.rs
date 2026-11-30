//! Node child-process conformance tests: class private members.

use super::*;

#[test]
fn private_fields_keep_class_creation_identity_and_atomic_internal_initialization() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-private-field-identity.js"),
        &[],
    );
}
