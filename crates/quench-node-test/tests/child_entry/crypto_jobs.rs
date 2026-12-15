//! Node child-process conformance tests: crypto jobs.

use super::*;
regression!(global_crypto_is_lazy_and_random_values_preserve_views);
regression!(native_internal_key_filters_and_raw_engine_binding_match_node);

#[test]
fn global_crypto_is_installed_before_commonjs_entry_and_preloads() {
    let directory = tempfile::tempdir().unwrap();
    let source = r#"const descriptor=Object.getOwnPropertyDescriptor(globalThis,'crypto');
console.log(JSON.stringify([typeof globalThis.crypto,descriptor.enumerable,descriptor.configurable,typeof descriptor.get,globalThis.crypto===require('crypto').webcrypto]));"#;
    std::fs::write(directory.path().join("preload.cjs"), source).unwrap();
    std::fs::write(directory.path().join("entry.cjs"), source).unwrap();
    for arguments in [
        vec!["entry.cjs"],
        vec!["--require", "./preload.cjs", "entry.cjs"],
    ] {
        compare_node_command(
            |command| {
                command.current_dir(directory.path()).args(&arguments);
            },
            Duration::from_secs(5),
        );
    }
}
regression!(native_builtin_setup_preserves_regexp_and_crypto_uses_canonical_streams);

#[test]
fn native_key_slots_preserve_material_comparison_and_reject_spoofed_brands() {
    compare_node_stream_source(include_str!("../../node-tests/test-native-key-slots.js"));
}
regression!(crypto_hash_handle_symbols_are_private_canonical_and_not_public_registry_keys);

#[test]
fn native_sdk_webcrypto_owns_public_namespace_and_real_import_generate_key_lifecycle() {
    compare_node_file_source_with_args(
        include_str!("../../node-tests/test-crypto-native-sdk-public-key-lifecycle.js"),
        &["--no-warnings", "--expose-internals"],
    );
}

#[test]
fn native_sdk_webcrypto_initializes_cold_global_and_preserves_random_policy() {
    compare_node_file_source_with_args(
        include_str!("../../node-tests/test-crypto-native-sdk-cold-global-random.js"),
        &["--no-warnings", "--expose-internals"],
    );
}

#[test]
fn crypto_original_sdk_hash_hmac_state_copy_and_errors() {
    compare_node_file_source_with_args(
        include_str!("../../node-tests/test-crypto-native-stateful-sdk-hash.js"),
        &["--no-warnings", "--expose-internals"],
    );
}

#[test]
fn crypto_original_sdk_hkdf_uses_native_provider_jobs_and_async_context() {
    compare_node_file_source_with_args(
        include_str!("../../node-tests/test-crypto-native-sdk-hkdf.js"),
        &["--no-warnings", "--expose-internals"],
    );
}

#[test]
fn crypto_native_jobs_resolve_legacy_provider_at_execution() {
    compare_node_file_source_with_args(
        include_str!("../../node-tests/test-crypto-native-digest-provider-transitions.js"),
        &["--no-warnings", "--expose-internals"],
    );
}

#[test]
fn crypto_original_sdk_pbkdf2_uses_provider_jobs_and_async_context() {
    compare_node_file_source_with_args(
        include_str!("../../node-tests/test-crypto-native-sdk-pbkdf2.js"),
        &["--no-warnings", "--expose-internals"],
    );
}

#[test]
fn crypto_original_sdk_key_family_owns_provider_keys_and_signature_jobs() {
    compare_node_file_source_with_args(
        include_str!("../../node-tests/test-crypto-native-sdk-key-family.js"),
        &["--no-warnings", "--expose-internals"],
    );
}

#[test]
fn crypto_native_sdk_domains_preserve_callback_resource_and_error_identity() {
    compare_node_file_source_with_args(
        include_str!("../../node-tests/test-crypto-native-sdk-domains.js"),
        &["--no-warnings", "--expose-internals"],
    );
}
