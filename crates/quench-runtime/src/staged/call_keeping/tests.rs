use super::*;
use crate::staged::Concrete;

const U: u64 = crate::value::TAG_UNDEFINED;

fn fill(window: KeepingWindow, passed: &[u64], rest: u64) -> [u64; 8] {
    let mut words = [0_u64; 8];
    fill_keeping(
        &mut Concrete::new(core::ptr::null()),
        words.as_mut_ptr() as u64,
        passed.as_ptr() as u64,
        passed.len() as u16,
        window,
        rest,
    );
    words
}

#[test]
fn a_keeping_window_takes_its_parameters_then_keeps_every_value() {
    let window = KeepingWindow {
        registers: 3,
        params: 1,
        keeps: true,
        gathers: false,
    };
    assert_eq!(fill(window, &[10, 20], U), [10, U, U, 10, 20, 0, 0, 0]);
    assert_eq!(
        KeepingRecord::of(window, 2),
        KeepingRecord {
            argc: 2,
            forwards: true,
            kept: 3
        }
    );
}

#[test]
fn a_rest_body_gathers_into_its_last_parameter() {
    let window = KeepingWindow {
        registers: 3,
        params: 2,
        keeps: false,
        gathers: true,
    };
    assert_eq!(fill(window, &[10, 20, 30], 99), [10, 99, U, 0, 0, 0, 0, 0]);
    assert_eq!(
        KeepingRecord::of(window, 3),
        KeepingRecord {
            argc: 2,
            forwards: false,
            kept: 0
        }
    );
    let view = KeepingWindow {
        keeps: true,
        ..window
    };
    assert_eq!(fill(view, &[10, 20, 30], U), [10, U, U, 10, 20, 30, 0, 0]);
}

#[test]
fn admission_takes_one_more_record_and_the_room() {
    assert!(concrete_admits_keeping(1, 2, 8, 8));
    assert!(!concrete_admits_keeping(2, 2, 8, 8));
    assert!(!concrete_admits_keeping(1, 2, 7, 8));
}
