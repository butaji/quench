//! Node child-process conformance tests: text decoders.

use super::*;

#[test]
fn util_text_codec_aliases_capture_initialized_global_constructors() {
    const SOURCE: &str = r#"
const util=require('util'),result=[],encoder=util.TextEncoder,decoder=util.TextDecoder;
result.push(typeof encoder,typeof decoder,encoder===globalThis.TextEncoder,decoder===globalThis.TextDecoder,encoder.name,decoder.name);
globalThis.TextEncoder=function replacedEncoder(){};globalThis.TextDecoder=function replacedDecoder(){};
result.push(require('util')===util,util.TextEncoder===encoder,util.TextDecoder===decoder);
const bytes=new encoder().encode('A€𤭢');result.push(Array.from(bytes),new decoder().decode(bytes));
console.log(JSON.stringify(result));
"#;
    let observations = compare_node_source_within(SOURCE, &[], Duration::from_secs(5));
    assert!(observations.iter().all(|observation| !observation.stdout.is_empty()));
}

#[test]
fn canonical_string_decoder_preserves_native_boundaries_and_live_state_views() {
    compare_node_stream_source(include_str!(
        "../../node-tests/test-string-decoder-native-state.js"
    ));
}
regression!(text_decoder_stream_boundaries_and_repeated_flush_match_node);
regression!(text_decoder_descriptors_validation_and_utf8_encoding_match_node);
regression!(text_decoder_stream_errors_recover_and_reset_bom_match_node);
