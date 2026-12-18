use super::{MAX_MASK_BYTES, RegisterMasks, RegisterSet, over_budget};

#[test]
fn the_window_budget_admits_past_4096_registers_and_exhausts_safely() {
    // 4097 registers span 9 windows; a small body is far inside the budget.
    assert!(!over_budget(9, 10));
    // 9 windows of a 60K-instruction body exceed 4 MiB of sets.
    assert!(over_budget(9, 60_000));
    assert!(!over_budget(9, 7_000));
    assert_eq!(MAX_MASK_BYTES, 4 << 20);
    assert_eq!(std::mem::size_of::<RegisterSet>(), 64);
}

#[test]
fn the_budget_fallback_is_a_sound_all_live_map() {
    // No per-pc entry: every consumer reads a register as conservatively live.
    let masks = RegisterMasks::Wide(Box::default());
    assert!(!masks.is_windowed());
    assert!(masks.get(0).is_none() && masks.live_at(0, 0).is_none());
}
