//! Bytecode tests: numeric lowering denotations.

use super::*;

#[test]
fn generated_js_denotations_cover_the_native_numeric_lowerings() {
    assert_eq!(Op::LoadConst.js_denotation(), JsDenotation::LoadConst);
    assert_eq!(Op::Move.js_denotation(), JsDenotation::Move);
    assert_eq!(
        Op::LoadLocalPlain.js_denotation(),
        JsDenotation::PlainLocalLoad
    );
    assert_eq!(
        Op::StoreLocalPlain.js_denotation(),
        JsDenotation::PlainLocalStore
    );
    assert_eq!(Op::GetField.js_denotation(), JsDenotation::GetField);
    assert_eq!(Op::LoadCapture.js_denotation(), JsDenotation::CapturedValue);
    assert_eq!(Op::Binary.js_denotation(), JsDenotation::NumericBinary);
    assert_eq!(Op::NumericAdd.js_denotation(), JsDenotation::NumericBinary);
    assert_eq!(
        Op::NumericMultiply.js_denotation(),
        JsDenotation::NumericBinary
    );
    assert_eq!(Op::Unary.js_denotation(), JsDenotation::NumericUnary);
    assert_eq!(Op::Return.js_denotation(), JsDenotation::Return);
    assert_eq!(Op::Call.js_denotation(), JsDenotation::Unsupported);
}
