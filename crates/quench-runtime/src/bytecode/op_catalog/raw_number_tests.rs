use super::{JsDenotation, Op};

#[test]
fn keeps_raw_number_agrees_with_the_numeric_denotation() {
    for op in (0..Op::COUNT).filter_map(Op::from_index) {
        let numeric = matches!(
            op.js_denotation(),
            JsDenotation::NumericBinary | JsDenotation::NumericUnary
        );
        assert_eq!(op.keeps_raw_number(), numeric, "opcode {}", op as u16);
    }
}
