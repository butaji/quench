use super::*;

#[test]
fn reporting_a_site_twice_does_not_consume_a_slot() {
    let first = LaneLeaves::NONE.with(LaneExit::At(1));
    assert!(first.with(LaneExit::At(1)) == first);
    assert!(first.with(LaneExit::At(2)) != first);
}

#[test]
fn overflow_stays_scattered_for_the_rest_of_the_body() {
    let full = (0..LANE_LEAVE_SITES)
        .map(LaneExit::At)
        .fold(LaneLeaves::NONE, LaneLeaves::with);
    assert!(full != LaneLeaves::Scattered);
    let overflow = full.with(LaneExit::At(LANE_LEAVE_SITES));
    assert!(overflow == LaneLeaves::Scattered);
    assert!(overflow.with(LaneExit::At(0)) == overflow);
}
