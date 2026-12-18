use super::*;

#[test]
fn a_hold_survives_history_and_stale_entries_until_reset() {
    let mut body = LaneBody::fresh(2, LaneLeaves::Scattered);
    assert!(body.count_entry());
    body.schedule(Runs::MAX, Runs::measured(41));
    assert!(body.held());
    assert!(!body.count_entry());
    assert_eq!(body.entries(), Runs::ONE);
    body.reset_entries();
    assert_eq!(body.entries(), Runs::ZERO);
    assert_eq!(body.recompiles, 2);
    assert!(matches!(body.stuck, LaneLeaves::Scattered));
    assert!(!body.held());
    assert!(body.count_entry());
}

#[test]
fn a_finite_gate_counts_retired_runs_exactly_once() {
    for history in 0..=7 {
        let mut body = LaneBody::fresh(0, LaneLeaves::NONE);
        body.schedule(Runs::measured(5), Runs::measured(history));
        for entry in 1..=6 {
            assert_eq!(body.count_entry(), history + entry >= 5);
        }
    }
}
