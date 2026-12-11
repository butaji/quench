use super::*;
use crate::staged::Concrete;

#[test]
fn a_call_returns_its_callees_completion_by_the_return_bit_alone() {
    assert!(concrete_returns_callee_completion(RETURN_REGISTER | 3));
    assert!(!concrete_returns_callee_completion(3));
    assert!(!concrete_returns_callee_completion(0));
}

#[test]
fn a_result_is_written_to_its_register_and_nothing_else() {
    let mut window = [0_u64; 4];
    let registers = window.as_mut_ptr() as u64;
    write_call_result(&mut Concrete::new(std::ptr::null()), registers, 2, 77);
    assert_eq!(window, [0, 0, 77, 0]);
    concrete_write_call_result(registers, 1, Value::integer(5));
    assert_eq!(window[1], Value::integer(5).to_bits());
}

#[test]
fn a_frame_completes_plainly_without_a_side_flag() {
    use crate::staged::protocol::plain_packed;
    assert!(completes_plainly(
        &mut Concrete::new(std::ptr::null()),
        plain_packed(3, 2, 0)
    ));
    assert!(!completes_plainly(
        &mut Concrete::new(std::ptr::null()),
        plain_packed(3, 2, frame::KEEPS_FLAG)
    ));
    assert!(
        completes_plainly(
            &mut Concrete::new(std::ptr::null()),
            plain_packed(3, 2, frame::BODY_FLAG)
        ),
        "a body flag is no side record"
    );
    let mut words = [0_u64; 9];
    words[8 - frame::CONTEXT_PACKED] = plain_packed(1, 0, frame::CROSSES_FLAG);
    let window = words.as_mut_ptr().wrapping_add(8) as u64;
    assert!(!concrete_frame_completes_plainly(window));
}

#[test]
fn side_flags_select_their_completion() {
    assert_eq!(concrete_side_flags(false, false, false, false, false), 0);
    assert_eq!(
        concrete_side_flags(false, false, false, false, true),
        frame::OWNS_FLAG
    );
    let flags = concrete_side_flags(true, false, true, false, false);
    assert_eq!(flags, frame::KEEPS_FLAG | frame::CROSSES_FLAG);
    let side = concrete_side_completion(crate::staged::protocol::plain_packed(4, 1, flags));
    assert!(side.sided && side.crosses);
    let side = concrete_side_completion(crate::staged::protocol::plain_packed(
        4,
        1,
        frame::ENV_FLAG | frame::COMPLETION_FLAG,
    ));
    assert!(side.sided && !side.crosses);
    assert!(!concrete_side_completion(crate::staged::protocol::plain_packed(4, 1, 0)).sided);
}

#[test]
fn the_header_return_admits_a_plain_frame_into_a_keeping_call() {
    use crate::staged::protocol::plain_packed;
    let plain = plain_packed(3, 1, 0);
    let sided = plain_packed(3, 1, frame::ENV_FLAG);
    let run = |packed, destination, into_body| {
        plain_return_admits(
            &mut Concrete::new(std::ptr::null()),
            packed,
            u64::from(destination),
            into_body,
        )
    };
    assert!(run(plain, 2, false));
    assert!(
        !run(plain, RETURN_REGISTER | 2, false),
        "a returning call takes the chain"
    );
    assert!(
        run(plain, RETURN_REGISTER | 2, true),
        "a body's call completes its own activation next"
    );
    assert!(!run(sided, 2, true), "a side record completes past the pop");
    let mut words = [0_u64; 9];
    words[8 - frame::CONTEXT_PACKED] = plain;
    words[8 - frame::CONTEXT_THIS] = 41;
    let window = words.as_mut_ptr().wrapping_add(8) as u64;
    assert_eq!(concrete_returning_this(window).to_bits(), 41);
    let mut registers = [0_u64, 9];
    assert_eq!(
        concrete_call_result(registers.as_mut_ptr() as u64, 1).to_bits(),
        9
    );
}

#[test]
fn the_plain_return_step_pops_the_header_and_writes_the_caller_register() {
    let mut caller = [0_u64; 4];
    let mut words = [0_u64; 9];
    words[8 - frame::CONTEXT_PACKED] = crate::staged::protocol::plain_packed(3, 1, 0);
    words[8 - frame::CONTEXT_CALL] = 77;
    words[8 - frame::CONTEXT_CALLER_REGISTERS] = caller.as_mut_ptr() as u64;
    let window = words.as_mut_ptr().wrapping_add(8) as u64;
    let mut plain = [0_u64; 4];
    let run = |plain: &mut [u64; 4], destination: Register, into_body: bool| {
        let at = plain.as_mut_ptr() as u64;
        step_plain_return_of(
            &mut Concrete::new(std::ptr::null()),
            at,
            window,
            9,
            into_body,
            |_, call| {
                assert_eq!(call, 77);
                u64::from(destination)
            },
            (),
        )
        .map(|caller| caller.call)
    };
    assert_eq!(run(&mut plain, 2, false), None, "no plain frame runs");
    plain[frame::PLAIN_DEPTH_AT / 8] = 1;
    assert_eq!(
        run(&mut plain, RETURN_REGISTER | 2, false),
        None,
        "a returning call takes the chain"
    );
    assert_eq!(
        plain[frame::PLAIN_DEPTH_AT / 8],
        1,
        "a declined return changes nothing"
    );
    assert_eq!(run(&mut plain, 2, false), Some(77));
    assert_eq!((plain[frame::PLAIN_DEPTH_AT / 8], caller[2]), (0, 9));
}

#[test]
fn a_settlement_stays_in_the_lane_unless_observed() {
    assert!(concrete_settles_in_lane(false));
    assert!(!concrete_settles_in_lane(true));
    assert!(concrete_settles_without_promise(false, false));
    assert!(!concrete_settles_without_promise(true, false));
    assert!(!concrete_settles_without_promise(false, true));
}

#[test]
fn a_strict_caller_under_proper_tail_calls_takes_the_general_path() {
    assert!(
        concrete_admits_returning_call(false, true),
        "without proper tail calls every return is admitted"
    );
    assert!(
        concrete_admits_returning_call(true, false),
        "a sloppy caller is admitted"
    );
    assert!(!concrete_admits_returning_call(true, true));
}
