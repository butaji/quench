//! Node child-process conformance tests: timers.

use super::*;
regression!(console_counters_and_timer_coercion_order_match_node);
regression!(native_timer_disposal_metadata_and_destroyed_phases_match_node);
regression!(native_immediate_destroyed_setter_failure_preserves_original_callback_ownership);
regression!(native_timer_custom_promisify_getters_preserve_exports_identity_and_mutation);
regression!(native_timer_primitive_aliases_cancel_original_handles_like_node);
regression!(native_timer_refresh_reactivates_original_slots_and_repeat_transitions_like_node);

#[test]
fn native_internal_timer_require_and_resolution_obey_exposure_flag() {
    let source = r#"for(const operation of [()=>require('internal/timers').setUnrefTimeout,()=>require.resolve('internal/timers')]){try{const value=operation();console.log(JSON.stringify([typeof value,typeof value==='string'?value:value.name]));}catch(error){console.log(JSON.stringify([error.name,error.code,error.message.split('\n')[0]]));}}
"#;
    for expose in [false, true] {
        compare_node_command(
            |command| {
                if expose {
                    command.arg("--expose-internals");
                }
                command.args(["-e", source]);
            },
            Duration::from_secs(5),
        );
    }
}
regression!(native_internal_timer_clock_preserves_metadata_and_monotonic_origin);
