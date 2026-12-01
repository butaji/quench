//! Lane region element tests: holes and hoists.

use super::*;

#[test]
fn a_hoisted_number_read_has_no_hole_test_and_any_other_read_keeps_it() {
    let observed = region(SUM, true, false);
    assert_eq!(
        hole_tests(&observed, &loop_body(&observed)),
        0,
        "a packed view's read has no hole test: {observed}"
    );
    let unobserved = region(SUM, false, false);
    assert!(
        hole_tests(&unobserved, &loop_body(&unobserved)) > 0,
        "a read no Number proof follows tests the hole: {unobserved}"
    );
}

#[test]
fn a_hoisted_store_calls_no_helper_in_its_loop_until_its_site_has_missed() {
    let unobserved = region(FILL, false, false);
    assert_eq!(
        index_set_calls(&unobserved, &loop_body(&unobserved)),
        0,
        "a never-missed store exits cold: {unobserved}"
    );
    let missed = region(FILL, false, true);
    assert!(
        index_set_calls(&missed, &loop_body(&missed)) > 0,
        "a recorded miss plans the helper arm: {missed}"
    );
}

#[test]
fn a_numeric_loop_over_an_array_loads_the_record_base_read_only_and_movable() {
    let numeric = region(
        "function sum(a) { var s = 0; for (var i = 0; i < 100; i++) { s += a[i]; } return s; }",
        true,
        false,
    );
    assert!(
        hoistable_loads(&numeric, &loop_body(&numeric)) > 0,
        "the record base is hoisted out of the loop: {numeric}"
    );
    let storing = region(FILL, false, false);
    assert_eq!(
        hoistable_loads(&storing, &loop_body(&storing)),
        0,
        "a loop that stores moves arrays: {storing}"
    );
}
