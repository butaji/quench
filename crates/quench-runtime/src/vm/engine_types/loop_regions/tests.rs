use super::*;

#[test]
fn one_partial_region_run_does_not_establish_body_work() {
    assert_eq!(body_trips(Runs::ZERO, None), Runs::ONE);
    assert_eq!(body_trips(Runs::ONE, Some(120)), Runs::ONE);
    assert_eq!(body_trips(Runs::measured(2), Some(6)), Runs::measured(6));
    assert_eq!(body_trips(Runs::measured(2), Some(0)), Runs::ZERO);
}
