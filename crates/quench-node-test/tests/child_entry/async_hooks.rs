//! Node child-process conformance tests: async hooks.

use super::*;
regression!(exposed_async_gc_collects_targets_after_the_current_job);

#[test]
fn util_custom_inspection_preserves_depth_receiver_and_hook_order() {
    const SOURCE: &str = r#"
const util=require('util'),inspect=util.inspect,key=Symbol.for('nodejs.util.inspect.custom'),result=[],calls=[];
const object={};Object.defineProperty(object,key,{value:function(depth,options,fn){calls.push([this===object,depth,options.depth,options.customInspect,fn===inspect]);return 'custom'}});
result.push(inspect(object,{depth:-1}),inspect({object},{depth:1}),inspect(object,{depth:null}));
let reads=0;const disabled={};Object.defineProperty(disabled,key,{get(){reads++;throw new Error('getter')}});
for(const customInspect of [false,0,null])result.push(inspect(disabled,{customInspect}));result.push(reads);
const returned={};Object.defineProperty(returned,key,{value(){return {value:1}}});result.push(inspect(returned,{depth:0}));
const self={value:1};Object.defineProperty(self,key,{value(){return this}});result.push(inspect(self));
function customFunction(){}customFunction[key]=()=> 'function hook';result.push(inspect(customFunction));
const error=new Error('unused');error[key]=()=> 'error hook';result.push(inspect(error));
const marker={};const getter={};Object.defineProperty(getter,'constructor',{get(){throw marker}});Object.defineProperty(getter,key,{value(){return 'no constructor getter'}});result.push(inspect(getter));
const prototype=Object.create(null);Object.defineProperty(prototype,'constructor',{value:{prototype}});let prototypeCalls=0;Object.defineProperty(prototype,key,{value(){prototypeCalls++;return 'unexpected'}});inspect(prototype);result.push(prototypeCalls);
const throwing={};Object.defineProperty(throwing,key,{value(){throw marker}});try{inspect(throwing)}catch(error){result.push(error===marker)}
const saved=inspect.custom;inspect.custom=Symbol('replacement');result.push(inspect(object));inspect.custom=saved;
console.log(JSON.stringify({result,calls}));
"#;
    assert!(!compare_node_source_within(SOURCE, &[], Duration::from_secs(5))[0].stdout.is_empty());
}
regression!(async_resource_hooks_preserve_scope_identity_receiver_and_destroy_order);
regression!(async_hooks_keep_active_snapshot_during_nested_subscription_changes);
regression!(native_stat_exact_bigint_metadata_matches_node_across_sync_callback_and_promises);
regression!(native_timer_callbacks_and_resource_projection_match_node);
regression!(native_timer_promise_options_validate_with_original_getters_and_coded_errors);
regression!(native_internal_unref_timers_and_promise_init_reference_state_match_node);
regression!(native_util_string_format_preserves_primitives_builtin_objects_and_original_hooks);
regression!(native_internal_microtask_queue_keeps_original_identity_and_job_order);
regression!(native_promise_inspection_preserves_slots_identity_and_rejection_handling);
regression!(canonical_inspection_previews_collection_iterators_without_consuming_or_public_hooks);

node_test! { async_iterator_protocol_and_secondary_realm_inheritance_match_node, "test-async-iterator-protocol.js" }

node_test! { generator_loop_return_preserves_cleanup_order_rejections_and_finally, "test-generator-loop-return.js" }

node_test! { async_delegated_return_unwinds_original_generator_finally, "test-async-delegate-return.js" }

node_test! { util_call_sites_capture_actual_metadata_without_error_hooks_and_use_node_validation, "test-util-real-call-sites.js" }

node_test! { shadow_realms_own_original_node_error_policy_default_hooks_and_private_fallbacks, "test-shadow-stack-policy-isolation.js", &["--no-warnings", "--expose-internals", "--experimental-shadow-realm", "--expose-gc"] }

node_test! { getter_operation_columns_remain_distinct_from_call_continuations, "test-getter-call-columns.js" }

node_test! { error_source_positions_preserve_captured_compiler_metadata_without_guest_hooks, "test-error-source-positions.js", &["--expose-gc", "--expose-internals", "--no-warnings"] }

node_test! { native_caller_location_uses_original_activations_independently_of_error_hooks, "test-native-caller-location.js", &["--expose-internals", "--no-warnings"] }

node_test! { utility_sdk_projection_preserves_mime_diff_timing_promise_state_and_uv_protocol_metadata, "test-util-sdk-projection.js", &["--expose-internals", "--no-warnings"] }

node_test! { original_sdk_test_harness_runs_hooks_subtests_contexts_and_mock_cleanup, "test-sdk-test-harness.js", &["--no-warnings", "--test-reporter=dot"] }

node_test! { promise_async_hooks_observe_real_resources_trigger_identity_and_job_order, "test-promise-async-hooks-lifecycle.js" }

node_test! { promise_hooks_keep_suspended_continuations_and_reactions_live_during_gc, "test-promise-hooks-gc-roots.js", &["--expose-gc"] }

node_test! { promise_init_hooks_can_settle_await_sources_reentrantly, "test-promise-init-reentry.js" }

node_test! { sdk_test_context_survives_native_ticks_timers_and_immediate_callbacks, "test-sdk-test-context-callbacks.js", &["--no-warnings", "--test-reporter=dot"] }

node_test! { native_tick_resources_own_mutable_callback_slots_and_complete_actual_hook_lifecycle, "test-tick-resource-canonical-slots.js" }

node_test! { awaited_primitives_use_enclosing_async_promise_parent_for_real_hook_resources, "test-await-primitive-promise-parent.js" }

node_test! { private_promise_job_snapshots_preserve_public_async_ids_and_isolated_stores, "test-async-private-job-identities.js", &["--no-warnings"] }

#[test]
fn native_secret_key_job_preserves_hook_order_and_async_local_context() {
    compare_node_file_source_with_args(
        include_str!("../../node-tests/test-crypto-native-keygen-hooks-context.js"),
        &["--no-warnings", "--expose-internals"],
    );
}
