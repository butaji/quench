use super::*;
use crate::Value;
use crate::staged::Concrete;
use crate::staged::protocol::{WindowContext, write_context};

#[test]
fn admission_takes_one_more_record_and_the_room() {
    assert!(concrete_admit_callback(3, 4, 10, 10));
    assert!(
        !concrete_admit_callback(4, 4, 10, 10),
        "the limit counts records"
    );
    assert!(!concrete_admit_callback(3, 4, 9, 10));
    assert!(concrete_below(0, 1) && !concrete_below(1, 1));
}

#[test]
fn a_window_takes_the_passed_words_then_undefined_then_the_kept() {
    let u = Value::UNDEFINED.to_bits();
    let arguments = [10_u64, 20, 30];
    let mut words = [0_u64; 8 + 7];
    let window = unsafe { words.as_mut_ptr().add(8) } as u64;
    let shape = CallbackWindow {
        registers: 4,
        passed: 1,
        argc: 3,
        keeps: true,
    };
    let context = WindowContext {
        this: 1,
        env: 2,
        capture: 3,
    };
    let stage = &mut Concrete::new();
    fill_callback(stage, window, arguments.as_ptr() as u64, shape);
    write_context(stage, window, context);
    assert_eq!(&words[8..], &[10, u, u, u, 10, 20, 30]);
    assert_eq!((words[7], words[6], words[5]), (1, 2, 3));
}

#[test]
fn held_words_fill_the_same_window() {
    let u = Value::UNDEFINED.to_bits();
    let mut words = [0_u64; 8 + 6];
    let window = unsafe { words.as_mut_ptr().add(8) } as u64;
    let shape = CallbackWindow {
        registers: 3,
        passed: 2,
        argc: 3,
        keeps: false,
    };
    let stage = &mut Concrete::new();
    fill_callback_words(stage, window, [7, 8, 9], shape);
    write_context(
        stage,
        window,
        WindowContext {
            this: 1,
            env: 2,
            capture: 3,
        },
    );
    assert_eq!(&words[8..11], &[7, 8, u]);
    assert_eq!(
        &words[11..],
        &[0, 0, 0],
        "a shape that keeps nothing writes nothing past its registers"
    );
}
