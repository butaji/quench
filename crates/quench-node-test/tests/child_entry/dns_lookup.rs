//! Node child-process conformance tests: dns lookup.

use super::*;

#[test]
fn net_lookup_callbacks_preserve_original_errors_order_metadata_and_preconnect_bytes() {
    compare_node_source(child_source!("net_lookup_callbacks_preserve_original_errors_order_metadata_and_preconnect_bytes.js"), &[], Duration::from_secs(20));
}

node_test! { function_prototype_info_lookups_preserve_native_accessor_layout_and_descriptor_transitions, "test-function-prototype-info-lookups.js", &["--expose-internals", "--no-warnings"] }

node_test! { net_listen_lifecycle_retains_dns_generations_callbacks_and_public_method_shapes, "test-net-listen-lifecycle.js", &["--expose-gc"] }

node_test! { net_dns_iterator_errors_close_once_preserve_original_abrupt_values_and_survive_gc, "test-net-dns-iterator-errors.js", &["--expose-gc"] }

#[test]
fn native_dns_lookup_policy_shares_promise_identity_defaults_and_numeric_bypass() {
    let source = include_str!("../../node-tests/test-native-dns-public-policy.js");
    compare_node_source(source, &["--no-warnings"], Duration::from_secs(15));
    compare_node_source(source, &["--no-warnings", "--dns-result-order=ipv4first"], Duration::from_secs(15));
}

node_test! { native_dns_binding_dispatch_preserves_request_identity_and_async_submission_errors, "test-native-dns-binding-dispatch.js", &["--expose-internals", "--no-warnings"] }

node_test! { native_dns_requests_preserve_async_resource_storage_and_gc_lifetime, "test-native-dns-request-lifetime.js", &["--expose-gc", "--no-warnings"] }

node_test! { native_dns_lowlevel_completion_reads_current_callback_and_retains_request_receiver, "test-native-dns-lowlevel-completion.js", &["--expose-internals", "--expose-gc", "--no-warnings"] }

node_test! { native_dns_promise_requests_own_mutable_resolvers_and_preserve_binding_address_values, "test-native-dns-promise-request-contract.js", &["--expose-internals", "--no-warnings"] }

#[test]
#[cfg(target_os = "linux")]
fn native_pool_reads_environment_at_first_dns_work_and_keeps_configuration() {
    compare_node_source(include_str!("../../node-tests/test-native-pool-first-use.js"), &["--no-warnings"], Duration::from_secs(15));
}

node_test! { native_pending_dns_and_crypto_keep_resources_and_als_across_gc, "test-native-pending-work-gc.js", &["--no-warnings", "--expose-gc"] }
