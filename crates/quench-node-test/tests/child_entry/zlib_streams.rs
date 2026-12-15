//! Node child-process conformance tests: zlib streams.

use super::*;
regression!(bounded_zlib_streams_match_node_roundtrips_and_close_lifecycle);
regression!(zlib_crc32_and_bounded_sync_inputs_match_node_errors_and_bytes);
regression!(zlib_callback_exceptions_escape_once_after_initial_jobs);
regression!(zlib_options_match_node_ranges_parameters_and_getter_order);
regression!(zlib_info_returns_captured_engines_and_preserves_handle_lifecycle);

#[test]
fn native_brotli_streaming_bytes_dictionaries_and_errors_match_node() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-native-brotli-streaming.js"),
        &[
            "--no-warnings",
            "--expose-internals",
            "--experimental-stream-iter",
        ],
    );
}

#[test]
fn native_zstd_streaming_frames_dictionaries_pledges_and_errors_match_node() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-native-zstd-streaming.js"),
        &[
            "--no-warnings",
            "--expose-internals",
            "--experimental-stream-iter",
        ],
    );
}
