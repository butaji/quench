use super::*;

const SIZING: OldGenerationSizing = OldGenerationSizing {
    tightest_eighths: 4,
    widest_eighths: 8,
    widen_from: Ratio::new(1, 13),
    tighten_below: Ratio::new(1, 13),
    headroom_tightest_eighths: 12,
    headroom_widest_eighths: 24,
    headroom_step_eighths: 4,
    headroom_widen_from: Ratio::new(1, 4),
    headroom_tighten_below: Ratio::new(1, 4),
    resident_headroom_eighths: 0,
};

/// A full collection that took `1 / share` of its cycle's work since the last one ended.
fn full_taking(state: &mut OldGenerationState, share: usize) {
    state.full_ended = true;
    state.start_full();
    // live x WORK_GC_PER_LIVE is the full collection's work, allocated x WORK_MUTATOR_PER_ALLOCATED the mutator's.
    let live = WORK_MUTATOR_PER_ALLOCATED;
    SIZING.after_collection(true, state, WORK_GC_PER_LIVE * (share - 1), live);
}

#[test]
fn cheap_full_collections_tighten_to_the_bound_and_costly_ones_widen() {
    let mut state = OldGenerationState::default();
    assert_eq!(SIZING.growth(&state), Ratio::new(8, 8));
    SIZING.after_collection(false, &mut state, 0, 0);
    assert_eq!(
        SIZING.growth(&state),
        Ratio::new(8, 8),
        "a minor collection moves nothing"
    );
    for _ in 0..8 {
        full_taking(&mut state, 1000);
    }
    assert_eq!(SIZING.growth(&state), Ratio::new(4, 8));
    full_taking(&mut state, 2);
    assert_eq!(SIZING.growth(&state), Ratio::new(5, 8));
}

#[test]
fn full_only_headroom_starts_tight_widens_under_costly_collections_and_tightens_when_cheap() {
    let mut state = OldGenerationState::default();
    assert_eq!(SIZING.headroom(&state), Ratio::new(12, 8));
    full_taking(&mut state, 1000);
    assert_eq!(
        SIZING.headroom(&state),
        Ratio::new(12, 8),
        "cheap collections keep the tightest headroom"
    );
    for _ in 0..4 {
        full_taking(&mut state, 2);
    }
    assert_eq!(
        SIZING.headroom(&state),
        Ratio::new(24, 8),
        "costly ones widen to the bound"
    );
    full_taking(&mut state, 1000);
    assert_eq!(SIZING.headroom(&state), Ratio::new(20, 8));
}

#[test]
fn the_first_full_collection_only_starts_the_clock() {
    let mut state = OldGenerationState::default();
    state.start_full();
    SIZING.after_collection(true, &mut state, 0, 0);
    assert_eq!(SIZING.growth(&state), Ratio::new(8, 8));
    assert!(state.full_ended);
}
