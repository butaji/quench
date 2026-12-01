use super::*;

fn bytes(write: impl FnOnce(&WireOutput)) -> Vec<u8> {
    let output = WireOutput::default();
    write(&output);
    output.take()
}

#[test]
fn numbers_match_v8_encodings() {
    assert_eq!(
        bytes(|out| put_number(out, f64::from(1 << 30))),
        [b'I', 0x80, 0x80, 0x80, 0x80, 0x08]
    );
    assert_eq!(bytes(|out| put_number(out, -1.0)), [b'I', 0x01]);
    assert_eq!(bytes(|out| put_number(out, 2f64.powi(31)))[0], b'N');
    assert_eq!(bytes(|out| put_number(out, -0.0))[0], b'N');
}

#[test]
fn bigints_carry_sign_and_byte_length() {
    assert_eq!(bytes(|out| put_bigint_contents(out, &0.into())), [0]);
    assert_eq!(
        bytes(|out| put_bigint_contents(out, &(-1).into())),
        [0x11, 1, 0, 0, 0, 0, 0, 0, 0]
    );
}

#[test]
fn varints_round_trip_and_truncate_like_v8() {
    let encoded = bytes(|out| write_uint64(out, u64::MAX));
    let mut input = WireInput::new(encoded.clone());
    assert_eq!(input.read_uint64(), Some(u64::MAX));
    let mut input = WireInput::new(encoded);
    assert_eq!(input.read_uint32(), Some(u32::MAX));
}
