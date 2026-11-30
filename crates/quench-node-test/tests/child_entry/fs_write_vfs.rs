//! Node child-process conformance tests: fs write vfs.

use super::*;

#[test]
fn native_vfs_descriptors_share_live_positions_registry_identity_and_close_ownership() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-native-vfs-descriptors.js"),
        &["--no-warnings", "--experimental-vfs", "--expose-internals"],
    );
}

#[test]
fn sdk_vfs_mount_lifecycle_and_native_reads_use_canonical_handler_state() {
    compare_node_file_source_with_args(
        include_str!("../../node-tests/test-sdk-vfs-read-bridge.js"),
        &["--experimental-vfs", "--expose-internals", "--no-warnings"],
    );
}

#[test]
fn sdk_vfs_handlers_preserve_receiver_argument_counts_results_and_errors() {
    compare_node_file_source_with_args(
        include_str!("../../node-tests/test-sdk-vfs-handler-protocol.js"),
        &["--experimental-vfs", "--expose-internals", "--no-warnings"],
    );
}

#[test]
fn sdk_vfs_mkdir_realpath_preserve_handler_protocol_and_result_projection() {
    compare_node_file_source_with_args(
        include_str!("../../node-tests/test-sdk-vfs-mkdir-realpath-protocol.js"),
        &["--experimental-vfs", "--expose-internals", "--no-warnings"],
    );
}

#[test]
fn sdk_vfs_open_preserves_flag_mode_validation_and_raw_path_dispatch() {
    compare_node_file_source_with_args(
        include_str!("../../node-tests/test-sdk-vfs-open-protocol.js"),
        &["--experimental-vfs", "--expose-internals", "--no-warnings"],
    );
}

#[test]
fn sdk_vfs_write_options_preserve_getter_order_identity_and_void_results() {
    compare_node_file_source_with_args(
        include_str!("../../node-tests/test-sdk-vfs-write-options-protocol.js"),
        &["--experimental-vfs", "--expose-internals", "--no-warnings"],
    );
}

#[test]
fn sdk_vfs_write_continuations_preserve_append_copying_loop_and_finally() {
    compare_node_file_source_with_args(
        include_str!("../../node-tests/test-sdk-vfs-write-continuation.js"),
        &["--experimental-vfs", "--expose-internals", "--no-warnings"],
    );
}

#[test]
fn sdk_vfs_write_native_effects_preserve_flags_bytes_and_descriptor_ownership() {
    compare_node_file_source_with_args(
        include_str!("../../node-tests/test-sdk-vfs-write-native-effects.js"),
        &["--experimental-vfs", "--expose-internals", "--no-warnings"],
    );
}

#[test]
fn sdk_vfs_write_fd_domains_and_append_delegation_match_source_policy() {
    compare_node_file_source_with_args(
        include_str!("../../node-tests/test-sdk-write-fd-domains.js"),
        &["--experimental-vfs", "--expose-internals", "--no-warnings"],
    );
}

#[test]
fn sdk_vfs_metadata_preserves_public_shape_options_accessors_and_error_boundaries() {
    let source = include_str!("../../node-tests/test-sdk-vfs-metadata-protocol.js");
    compare_node_file_source_with_args(source, &["--no-warnings", "--expose-internals"]);
    compare_node_file_source_with_args(
        source,
        &["--no-warnings", "--expose-internals", "--experimental-vfs"],
    );
}

#[test]
fn sdk_vfs_virtual_metadata_and_descriptor_lifecycle_match_configured_source() {
    compare_node_file_source_with_args(
        include_str!("../../node-tests/test-sdk-vfs-metadata-lifecycle.js"),
        &["--no-warnings", "--experimental-vfs"],
    );
}
