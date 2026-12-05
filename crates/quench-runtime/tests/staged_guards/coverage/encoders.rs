//! The encoders beside their decode arms: each `Operation::encode_*` writes the record its arm
//! reads back as the same variant with the fields it keeps.

use super::*;

/// The encoders beside their decode arms (`Operation::encode_*`) write records the arm reads back as
/// the same variant with the fields it keeps. Asserted here, not by the encoders' debug assertions,
/// which this profile may compile out.
#[test]
fn staged_encoders_round_trip_through_their_decode_arms() {
    for (a, b, c, imm) in [(0u16, 1u16, 0u16, 0u32), (3, 7, 2, 5), (9, 4, 1, 40)] {
        round_trip_moves_and_jumps(a, b, imm);
        round_trip_fields(a, b, c, imm);
        round_trip_loads_and_calls(a, b, c, imm);
    }
    assert!(
        matches!(Row::of(Row::encode_nop()), Some(Operation::Nop)),
        "nop"
    );
    assert!(Row::is_call_index(Row::encode_call(0, 1, 0, 0).op() as u16));
    assert!(!Row::is_call_index(Row::encode_nop().op() as u16));
}

/// The move and jump encoders round-trip through their decode arms.
fn round_trip_moves_and_jumps(a: u16, b: u16, imm: u32) {
    let record = Row::encode_move(a, b);
    assert!(
        matches!(Row::of(record), Some(Operation::Move { destination, source }) if destination == a && source == b),
        "move {a} {b}"
    );
    let record = Row::encode_jump(imm);
    assert!(
        matches!(Row::of(record), Some(Operation::Jump)) && record.imm() == imm,
        "jump {imm}"
    );
}

/// The field encoders, a get and a set on either base, round-trip through their decode arms.
fn round_trip_fields(a: u16, b: u16, c: u16, imm: u32) {
    let record = Row::encode_get_field(a, b, c, imm);
    assert!(
        matches!(Row::of(record), Some(Operation::GetField { destination, .. }) if destination == a),
        "get_field {a} {b} {c} {imm}: {:?}",
        Row::of(record).is_some()
    );
    for record in [
        Row::encode_set_field(a, b, c, imm),
        Row::encode_set_this_field(a, b, c, imm),
    ] {
        assert!(
            matches!(Row::of(record), Some(Operation::SetField { value, atom, site, .. })
            if value == a && atom == record.atom_index() && site == record.cache_site_index()),
            "set_field {a} {b} {c} {imm}"
        );
    }
}

/// The capture load and the call and construct encoders round-trip through their decode arms.
fn round_trip_loads_and_calls(a: u16, b: u16, c: u16, imm: u32) {
    let record = Row::encode_load_capture(a, b, c, imm);
    assert!(
        matches!(Row::of(record), Some(Operation::LoadCapture { destination, depth, slot, .. })
        if destination == a && depth == record.capture_depth() && slot == record.capture_slot()),
        "load_capture {a} {imm}"
    );
    assert!(
        matches!(
            Row::of(Row::encode_call(a, b, c, imm)),
            Some(Operation::Call(_))
        ),
        "call {a} {b} {c} {imm}"
    );
    assert!(
        matches!(
            Row::of(Row::encode_construct(a, b, c, imm)),
            Some(Operation::Call(_))
        ),
        "construct {a} {b} {c} {imm}"
    );
}
