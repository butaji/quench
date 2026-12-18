use super::*;
use oxc_ast::ast::BinaryOperator as B;

#[test]
fn each_operator_class_takes_its_plan() {
    assert_eq!(relation_probes(B::StrictInequality as u32), STRICT);
    assert_eq!(relation_probes(B::Equality as u32), LOOSE);
    assert_eq!(relation_probes(BINARY_OP_VALUE_EQUAL), VALUE_EQUAL);
    assert_eq!(relation_probes(BINARY_OP_VALUE_NOT_EQUAL), VALUE_EQUAL);
    assert_eq!(relation_probes(B::LessThan as u32), ORDERING);
    assert_eq!(relation_probes(B::Instanceof as u32), INSTANCE);
    assert_eq!(relation_probes(B::In as u32), MEMBERSHIP);
    assert_eq!(relation_probes(B::BitwiseAnd as u32), TRUTH);
    assert!(is_relation(B::In as u32) && !is_relation(B::Addition as u32));
    assert!(is_relation(BINARY_OP_VALUE_EQUAL) && is_relation(BINARY_OP_VALUE_NOT_EQUAL));
    assert_eq!(binary_probes(B::Addition as u32), ADDITION);
    assert_eq!(binary_probes(B::Exponential as u32), EXPONENTIAL);
    assert_eq!(binary_probes(B::Division as u32), ARITHMETIC);
}
