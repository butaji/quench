//! Node child-process conformance tests: string encodings.

use super::*;

const UTIL_TEXT_OPERATIONS_MATCH_NODE_WITHOUT_UTF16_LOSS_SOURCE: &str = r#"
      const util = require('util');
      const texts = ['', 'plain', '\x1b', '\x1b[', '\x1b[31mred\x1b[0m',
        '\x1b(Btext', '\x9b2Jtext', '\x1b]8;;https://a/b?x=1&y=2\x07link\x1b]8;;\x07',
        '\x1b]8;;https://a\x1b\\link\x1b]8;;\x1b\\', '\ud800\x1b[31m\udfff',
        '\x1b[99999mtext', '\x1b[31☃text', '\x1b]unterminated', '😀\x1b[0m😀',
        '\x1b]8;;https://example.com/(foo\x07label\x1b]8;;\x07',
        '\x1b]8;;https://example.com/foo)bar\x9clabel\x1b]8;;\x9c',
        '\x1b[38:2:255:0:0mHello\x1b[0m', '\x1b[4:3mUnderline\x1b[4:0m'];
      console.log(JSON.stringify(texts.map(text=>util.stripVTControlCharacters(text))));
      const envs = ['', 'Z=1\nA=2\nZ=3', 'A=1#comment\nB=x #rest',
        'A=`x\\n`\nB="x\\n\\r"\nC=\'x\\n\'', 'A="one\ntwo"\nB=three',
        'bad key=x\n1key=y\n=value\nexport   Z=z', 'A=\nB=2', 'A="unterminated\nB=2',
        'A=x\r\nB=y\r\n', '\t #comment\n X = y ', 'A="a"ignored\nB=b'];
      console.log(JSON.stringify(envs.map(text=> {
        const result=util.parseEnv(text);
        return [Object.getPrototypeOf(result)===null,Object.entries(result),
          Object.values(Object.getOwnPropertyDescriptors(result)).map(d=>[d.writable,d.enumerable,d.configurable])];
      })));
      const fs = require('fs');
      for (const key of ['QUENCH_ORACLE_A','QUENCH_ORACLE_B','QUENCH_ORACLE_C']) delete process.env[key];
      fs.writeFileSync('oracle.env', 'QUENCH_ORACLE_A=first\nQUENCH_ORACLE_A=last#comment\nQUENCH_ORACLE_B="one\\ntwo"\nQUENCH_ORACLE_C=`keep\\n`');
      process.loadEnvFile('oracle.env');
      console.log(JSON.stringify(['QUENCH_ORACLE_A','QUENCH_ORACLE_B','QUENCH_ORACLE_C'].map(key=>process.env[key])));
      console.log(JSON.stringify(['stripVTControlCharacters','parseEnv'].map(name=>[
        util[name].name,util[name].length,
        [undefined,null,{},[],42,true,1n,Symbol('x')].map(value=>{
          try{util[name](value);return 'pass'}catch(e){return [e.name,e.code,e.message]}
        })])));
    "#;

#[test]
fn util_text_operations_match_node_without_utf16_loss() {
    let directory = tempfile::tempdir().unwrap();
    compare_node_command(
        |command| {
            command.current_dir(directory.path()).args([
                "-e",
                UTIL_TEXT_OPERATIONS_MATCH_NODE_WITHOUT_UTF16_LOSS_SOURCE,
            ]);
        },
        Duration::from_secs(5),
    );
}
regression!(binary_base64_globals_preserve_utf16_coercion_validation_and_identity);
regression!(buffer_string_encoding_uses_intrinsic_bytes_without_guest_iterator_hooks);
regression!(buffer_private_encoding_does_not_consult_typed_length_or_subarray_hooks);
regression!(string_repeat_node_limit_errors_and_lazy_lengths_match_node);
regression!(native_buffer_search_matches_node_offsets_bounds_encodings_and_original_hooks);
regression!(native_buffer_write_preserves_overloads_encodings_bounds_backing_and_hooks);
regression!(native_buffer_string_conversion_preserves_bounds_metadata_encodings_and_original_hooks);
regression!(native_buffer_string_slices_preserve_detached_views_and_original_conversion_errors);

#[test]
fn native_encoding_and_array_buffer_copy_match_stable_slots_and_byte_ranges() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-native-encoding-bytes.js"),
        &["--no-warnings", "--expose-internals"],
    );
}
regression!(uri_globals_preserve_node_error_messages_and_utf16);
regression!(write_sync_raw_views_positions_encoding_fallbacks_and_native_errors_match_node);

#[cfg(unix)]
regression!(os_user_info_reads_account_records_and_native_encodings_without_public_hooks);
regression!(stack_function_names_follow_mutation_after_capture_and_preserve_utf16_without_getters);
regression!(errors_and_stack_rendering_preserve_utf16_and_capture_targets_observe_original_getters);

#[test]
fn source_positions_use_javascript_line_terminators_and_utf16_columns() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-source-line-terminators.js"),
        &[],
    );
}
