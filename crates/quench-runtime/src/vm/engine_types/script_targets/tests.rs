use super::*;

#[test]
fn function_links_follow_the_view_through_rotation_and_eviction() {
    let mut targets = ScriptTargets::with_len(SCRIPT_CALL_TARGETS_INITIAL);
    let mut target = EMPTY_SCRIPT_CALL_TARGET;
    target.function = 7;
    targets.record(0, target, false);
    targets.entries[0].registers = 12;
    assert_eq!(targets.for_function(7).unwrap().registers, 12);
    targets.displace(0);
    target.function = 8;
    targets.record(0, target, false);
    assert_eq!(targets.for_function(7).unwrap().registers, 12);
    targets.displace(0);
    assert!(targets.for_function(7).is_none());
    targets.clear();
    assert!(targets.for_function(8).is_none());
}

#[test]
fn moving_an_older_closure_preserves_a_newer_link_and_numeric_reuse_retires_it() {
    let mut targets = ScriptTargets::with_len(SCRIPT_CALL_TARGETS_INITIAL);
    let mut target = EMPTY_SCRIPT_CALL_TARGET;
    targets.record(0, target, false);
    target.registers = 9;
    targets.record(2, target, false);
    targets.displace(0);
    assert_eq!(targets.for_function(0).unwrap().registers, 9);
    assert!(targets.for_function(FUNCTION_TARGETS as u32).is_none());
    targets.record(2, target, true);
    assert!(targets.for_function(0).is_none());
}
