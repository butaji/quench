//! Node child-process conformance tests: text decoders.

use super::*;

#[test]
fn util_text_codec_aliases_capture_initialized_global_constructors() {
    let observations = compare_node_source(child_source!("util_text_codec_aliases_capture_initialized_global_constructors.js"), &[], Duration::from_secs(5));
    assert!(observations.iter().all(|observation| !observation.stdout.is_empty()));
}

node_test! { canonical_string_decoder_preserves_native_boundaries_and_live_state_views, "test-string-decoder-native-state.js" }
regression!(text_decoder_stream_boundaries_and_repeated_flush_match_node);
regression!(text_decoder_descriptors_validation_and_utf8_encoding_match_node);
regression!(text_decoder_stream_errors_recover_and_reset_bom_match_node);
