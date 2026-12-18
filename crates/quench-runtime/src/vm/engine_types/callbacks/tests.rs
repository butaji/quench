use super::*;

#[test]
fn feedback_never_drops_a_class_bit() {
    for bits in 0..=u16::MAX {
        let decoded = OperandKinds::from_fact(SiteFact::Operands(bits));
        assert_eq!(decoded.map(|kinds| u16::from(kinds.0)), (bits <= u16::from(u8::MAX)).then_some(bits));
    }
    assert_eq!(OperandKinds::from_fact(SiteFact::Decoded), Some(OperandKinds::NONE));
}
