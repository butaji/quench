//! Staged coverage tests: lane handlers.

use super::*;

#[test]
fn lane_handlers_run_their_step_directly_or_through_one_own_wrapper() {
    let code = "fn wrap() { step_in_place_call_of(a, b) }\n\
        fn lane_wrapped() { if wrap().is_none() { miss() } }\n\
        fn lane_hand() { r.set(a, b) }\n";
    let bodies = named_function_bodies(code);
    let staged: Vec<bool> = lane_handlers_staged(&bodies)
        .into_iter()
        .map(|(_, staged)| staged)
        .collect();
    assert_eq!(staged, [true, true, false]);
}
