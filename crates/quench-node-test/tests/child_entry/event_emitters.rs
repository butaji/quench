//! Node child-process conformance tests: event emitters.

use super::*;

#[test]
fn emitter_inspection_unwraps_once_and_preserves_raw_copies_and_filters() {
    assert!(!compare_node_source(child_source!("emitter_inspection_unwraps_once_and_preserves_raw_copies_and_filters.js"), &[], Duration::from_secs(5))[0].stdout.is_empty());
}

#[test]
fn emitter_callable_construction_matches_metadata_defaults_and_numeric_counters() {
    assert!(!compare_node_source(child_source!("emitter_callable_construction_matches_metadata_defaults_and_numeric_counters.js"), &[], Duration::from_secs(5))[0].stdout.is_empty());
}

#[test]
fn emitter_capture_rejections_preserves_thenable_identity_and_tick_order() {
    assert!(!compare_node_source(child_source!("emitter_capture_rejections_preserves_thenable_identity_and_tick_order.js"), &[], Duration::from_secs(5))[0].stdout.is_empty());
}

#[test]
fn emitter_removal_preserves_duplicate_notifications_and_numeric_rules() {
    assert!(!compare_node_source(child_source!("emitter_removal_preserves_duplicate_notifications_and_numeric_rules.js"), &[], Duration::from_secs(5))[0].stdout.is_empty());
}

#[test]
fn emitter_public_method_metadata_and_once_override_order_match_node() {
    assert!(!compare_node_source(child_source!("emitter_public_method_metadata_and_once_override_order_match_node.js"), &[], Duration::from_secs(5))[0].stdout.is_empty());
}
regression!(emitter_async_resource_preserves_brands_hooks_and_scoped_dispatch);

#[test]
fn events_async_iterator_initialization_preserves_freeze_before_observation() {
    let observations = compare_node_source(child_source!("events_async_iterator_initialization_preserves_freeze_before_observation.js"), &[], Duration::from_secs(15));
    assert_eq!(
        String::from_utf8_lossy(&observations[1].stdout).trim(),
        r#"{"complete":true}"#
    );
}
