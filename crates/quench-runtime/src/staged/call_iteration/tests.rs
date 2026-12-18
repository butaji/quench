use super::*;

const ATOMS: StepAtoms = StepAtoms { done: 3, value: 4 };

#[test]
fn a_resume_is_admitted_below_the_limit_and_not_for_a_returning_call() {
    assert_eq!(concrete_admit_resume(0, 1), Some(0));
    assert_eq!(concrete_admit_resume(1, 1), None);
    assert!(resumes_at_site(Register::from_raw(5)) && !resumes_at_site(Register::from_raw(5 | RETURN_REGISTER)));
}

#[test]
fn the_reads_must_be_done_then_value() {
    assert!(concrete_reads_step(3, 4, ATOMS));
    assert!(!concrete_reads_step(4, 3, ATOMS));
}

#[test]
fn a_delivery_writes_done_and_flag_and_the_value_only_once_yielded() {
    let marker = Value::integer(77);
    let mut window = [marker; 4];
    let reads = StepReads {
        done: Register::from_raw(0),
        value: Register::from_raw(2),
        flag: Some(Register::from_raw(1)),
    };
    concrete_step_yielded(window.as_mut_ptr(), reads, Value::integer(9));
    assert_eq!(
        window,
        [Value::FALSE, Value::FALSE, Value::integer(9), marker]
    );
    let mut window = [marker; 4];
    concrete_step_finished(
        window.as_mut_ptr(),
        StepReads {
            flag: None,
            ..reads
        },
    );
    assert_eq!(
        window,
        [Value::TRUE, marker, marker, marker],
        "a finished step leaves the value register"
    );
}
