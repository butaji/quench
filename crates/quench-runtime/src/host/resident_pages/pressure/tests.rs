use super::*;
use std::sync::atomic::{AtomicBool, AtomicUsize};

fn new_high() -> NewHigh {
    NewHigh {
        resident: AtomicUsize::new(0),
        refaulted: AtomicUsize::new(0),
        pending_release_file: AtomicUsize::new(0),
        collections_since_release: AtomicUsize::new(0),
        has_collection_release: AtomicBool::new(false),
    }
}

fn eval(high: &NewHigh, resident: usize, file: usize, pace_elapsed: bool) -> Option<usize> {
    high.evaluate_collection(resident, file, pace_elapsed, false)
}

#[test]
fn new_high_captures_baseline_before_firing_on_file_and_resident_growth() {
    let high = new_high();
    let (mb, step) = (1usize << 20, NEW_HIGH_FILE_MARGIN_BYTES);
    for _ in 0..3 {
        assert_eq!(eval(&high, 32 * mb, 3 * mb, false), None);
    }
    assert_eq!(eval(&high, 32 * mb + step, 3 * mb, false), None);
    assert_eq!(eval(&high, 33 * mb, 3 * mb + step, false), Some(3 * mb + step));
    high.released_now();
    assert_eq!(eval(&high, 34 * mb, 4 * mb, false), None);
    assert_eq!(eval(&high, 34 * mb, 4 * mb, false), None);
    assert_eq!(eval(&high, 33 * mb, 4 * mb + step, false), None);
    assert_eq!(eval(&high, 34 * mb, 4 * mb + step, false), Some(4 * mb + step));
}

#[test]
fn periodic_release_runs_once_before_baseline_then_requires_file_growth() {
    let high = new_high();
    let mb = 1usize << 20;
    assert_eq!(eval(&high, 32 * mb, 10 * mb, true), Some(10 * mb));
    high.record_collection_release(10 * mb);
    for _ in 0..3 {
        assert_eq!(eval(&high, 32 * mb, 8 * mb, true), None);
    }
    assert_eq!(
        eval(&high, 32 * mb, 8 * mb + NEW_HIGH_FILE_MARGIN_BYTES, true),
        Some(8 * mb + NEW_HIGH_FILE_MARGIN_BYTES)
    );
}

#[test]
fn recurring_two_phase_working_set_stops_periodic_ping_pong() {
    let high = new_high();
    let mib = 1usize << 20;
    let (base_file, phase_file, cold_file) = ((58 * mib) / 10, (65 * mib) / 10, (85 * mib) / 10);
    assert_eq!(eval(&high, 32 * mib, 14 * mib, true), Some(14 * mib));
    high.record_collection_release(14 * mib);
    assert_eq!(eval(&high, 32 * mib, base_file, true), None);
    assert_eq!(eval(&high, 32 * mib, base_file, true), None);
    assert_eq!(eval(&high, 32 * mib, phase_file, true), Some(phase_file));
    high.record_collection_release(phase_file);
    assert_eq!(eval(&high, 32 * mib, base_file, true), None);
    assert_eq!(eval(&high, 32 * mib, base_file, true), None);
    assert_eq!(eval(&high, 32 * mib, phase_file, true), None);
    assert_eq!(eval(&high, 32 * mib, phase_file, true), None);
    assert_eq!(eval(&high, 32 * mib, cold_file, true), Some(cold_file));
}

#[test]
fn no_uffd_fault_around_releases_large_file_pages_beside_large_heap() {
    let mb = 1usize << 20;
    assert_eq!(new_high().evaluate_collection(128 * mb, 10 * mb, true, false), None);
    assert_eq!(
        new_high().evaluate_collection(128 * mb, 10 * mb, true, true),
        Some(10 * mb)
    );
}
