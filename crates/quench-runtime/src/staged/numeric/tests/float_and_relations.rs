//! Staged numeric tests: float and relations.

use super::*;

#[test]
fn staged_mixed_int_float_operands_widen_to_binary64() {
    assert_eq!(
        concrete_arithmetic(
            NumberWord::Int(3),
            NumberWord::Float(0.5),
            NumberArithmetic::Add,
            Domain::Float64,
            Overflow::Exit
        ),
        Some(NumberWord::Float(3.5))
    );
    assert_eq!(
        concrete_arithmetic(
            NumberWord::Float(0.5),
            NumberWord::Int(4),
            NumberArithmetic::Multiply,
            Domain::Float64,
            Overflow::Exit
        ),
        Some(NumberWord::Float(2.0))
    );
}

#[test]
fn staged_number_relations_are_ieee_comparisons_in_both_domains() {
    use NumberRelation::{Equal, GreaterEqual, GreaterThan, LessEqual, LessThan, NotEqual};
    for (relation, expected) in [
        (Equal, false),
        (NotEqual, true),
        (LessThan, true),
        (LessEqual, true),
        (GreaterThan, false),
        (GreaterEqual, false),
    ] {
        assert_eq!(
            concrete_relation(
                NumberWord::Int(2),
                NumberWord::Int(3),
                relation,
                Domain::Int32
            ),
            expected,
            "int {relation:?}"
        );
        assert_eq!(
            concrete_relation(
                NumberWord::Float(2.5),
                NumberWord::Float(3.5),
                relation,
                Domain::Float64
            ),
            expected,
            "float {relation:?}"
        );
    }
}

#[test]
fn staged_equal_operands_satisfy_the_reflexive_relations() {
    use NumberRelation::{Equal, GreaterEqual, LessEqual};
    for relation in [Equal, LessEqual, GreaterEqual] {
        assert!(
            concrete_relation(
                NumberWord::Int(2),
                NumberWord::Int(2),
                relation,
                Domain::Int32
            ),
            "int equal {relation:?}"
        );
        assert!(
            concrete_relation(
                NumberWord::Float(2.5),
                NumberWord::Float(2.5),
                relation,
                Domain::Float64
            ),
            "float equal {relation:?}"
        );
    }
}

#[test]
fn staged_zero_infinity_and_mixed_relations_follow_the_numbers() {
    use NumberRelation::{Equal, LessThan};
    assert!(concrete_relation(
        NumberWord::Float(-0.0),
        NumberWord::Float(0.0),
        Equal,
        Domain::Float64
    ));
    assert!(concrete_relation(
        NumberWord::Int(3),
        NumberWord::Float(3.5),
        LessThan,
        Domain::Float64
    ));
    assert!(!concrete_relation(
        NumberWord::Float(f64::INFINITY),
        NumberWord::Float(1.0),
        LessThan,
        Domain::Float64
    ));
}
