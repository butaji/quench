//! The encoders beside their decode arms: each `Operation::encode_*` writes the record its arm
//! reads back as the same variant with the fields it keeps.

use super::*;
use quench_runtime::bytecode::Register;

/// The encoders beside their decode arms (`Operation::encode_*`) write records the arm reads back as
/// the same variant with the fields it keeps. Asserted here, not by the encoders' debug assertions,
/// which this profile may compile out.
#[test]
fn staged_encoders_round_trip_through_their_decode_arms() {
    for (a, b, c, imm) in [
        (Register::from_raw(0), Register::from_raw(1), 0u16, 0u32),
        (Register::from_raw(3), Register::from_raw(7), 2, 5),
        (Register::from_raw(9), Register::from_raw(4), 1, 40),
    ] {
        round_trip_moves_and_jumps(a, b, imm);
        round_trip_fields(a, b, c, imm);
        round_trip_loads_and_calls(a, b, c, imm);
    }
    assert!(
        Row::of(Row::encode_nop()).is_some_and(|op| op.as_nop().is_some()),
        "nop"
    );
    assert!(Row::is_call_index(
        Row::encode_call(Register::from_raw(0), Register::from_raw(1), 0, 0).op() as u16
    ));
    assert!(!Row::is_call_index(Row::encode_nop().op() as u16));
}

/// The move and jump encoders round-trip through their decode arms.
fn round_trip_moves_and_jumps(a: Register, b: Register, imm: u32) {
    let record = Row::encode_move(a, b);
    assert!(
        Row::of(record).and_then(Row::as_move).is_some_and(|m| m.destination == a && m.source == b),
        "move {a:?} {b:?}"
    );
    let record = Row::encode_jump(imm);
    assert!(
        Row::of(record).is_some_and(|op| op.as_jump().is_some()) && record.imm() == imm,
        "jump {imm}"
    );
}

/// The field encoders, a get and a set on either base, round-trip through their decode arms.
fn round_trip_fields(a: Register, b: Register, c: u16, imm: u32) {
    let record = Row::encode_get_field(a, b, c, imm);
    assert!(
        Row::of(record).and_then(Row::as_get_field).is_some_and(|g| g.destination == a),
        "get_field {a:?} {b:?} {c} {imm}: {:?}",
        Row::of(record).is_some()
    );
    for record in [
        Row::encode_set_field(a, b, c, imm),
        Row::encode_set_this_field(a, b, c, imm),
    ] {
        assert!(
            Row::of(record).and_then(Row::as_set_field).is_some_and(|s| s.value == a
                && s.atom == record.atom_index()
                && s.site == record.cache_site_index()),
            "set_field {a:?} {b:?} {c} {imm}"
        );
    }
}

/// The capture load and the call and construct encoders round-trip through their decode arms.
fn round_trip_loads_and_calls(a: Register, b: Register, c: u16, imm: u32) {
    let record = Row::encode_load_capture(a, b.raw(), c, imm);
    assert!(
        Row::of(record).and_then(Row::as_load_capture).is_some_and(|l| l.destination == a
            && l.depth == record.capture_depth()
            && l.slot == record.capture_slot()),
        "load_capture {a:?} {imm}"
    );
    assert!(
        Row::of(Row::encode_call(a, b, c, imm)).is_some_and(|op| op.as_call().is_some()),
        "call {a:?} {b:?} {c} {imm}"
    );
    assert!(
        Row::of(Row::encode_construct(a, b, c, imm)).is_some_and(|op| op.as_call().is_some()),
        "construct {a:?} {b:?} {c} {imm}"
    );
}
