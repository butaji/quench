//! Node child-process conformance tests: buffer construction.

use super::*;
regression!(buffer_alloc_supports_construction_and_ordinary_calls);
regression!(buffer_pool_size_preserves_public_configuration_and_legacy_numeric_construction);
regression!(native_buffer_from_and_copy_bytes_preserve_conversion_bounds_brands_and_hooks);
regression!(internal_fast_buffer_shares_public_buffer_identity_and_backing);

node_test! { native_buffer_backing_allocations_preserve_real_alignment_and_snapshots, "test-native-buffer-allocation.js", &["--no-warnings", "--expose-internals", "--expose-gc"] }

node_test! { native_buffer_pool_shares_real_aligned_backing_and_preserves_reentrant_copies, "test-native-buffer-pool.js", &["--no-warnings", "--experimental-stream-iter"] }

node_test! { native_buffer_unsafe_allocations_preserve_alignment_pooling_snapshots_and_errors, "test-native-buffer-unsafe-alignment.js", &["--no-warnings", "--expose-internals", "--expose-gc"] }

node_test! { native_buffer_concat_preserves_pooling_proxy_reads_reentrancy_and_padding, "test-native-buffer-concat-pool.js" }

node_test! { native_buffer_latin1_classifies_actual_units_and_preserves_original_validation, "test-native-buffer-latin1.js", &["--no-warnings", "--expose-internals"] }

node_test! { native_buffer_public_policy_captures_original_validators_and_coded_constructors, "test-native-buffer-policy-captures.js", &["--no-warnings", "--expose-internals"] }

#[test]
fn buffer_prototype_keys_match_node() {
    // A prototype made before `buffer.js` loads ends with the keys the library gives it, in
    // the library's order and with its attributes, as one the library made itself.
    let directory = buffer_parity_directory();
    let probe = "const p = Object.getPrototypeOf(globalThis.__first());
      console.log(JSON.stringify(Reflect.ownKeys(p).map(k => [String(k), Object.getOwnPropertyDescriptor(p, k)]).map(([k, d]) => [k, 'value' in d, d.enumerable, d.configurable, d.writable])));";
    let eager = directory.path().join("eager.cjs");
    std::fs::write(
        &eager,
        format!("globalThis.__first = () => Buffer.alloc(1);\n{probe}"),
    )
    .unwrap();
    let lazy = directory.path().join("lazy.cjs");
    std::fs::write(&lazy, format!("globalThis.__first = () => require('fs').readFileSync(__dirname + '/small.bin');\n{probe}")).unwrap();
    let eager = run_quench(&eager, &[]);
    assert!(
        eager.contains("readBigUInt64LE") && eager.contains("nodejs.util.inspect.custom"),
        "{eager}"
    );
    assert_eq!(run_quench(&lazy, &[]), eager);
}
