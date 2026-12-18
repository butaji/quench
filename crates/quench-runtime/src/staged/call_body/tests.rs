use super::*;

#[test]
fn a_body_call_admits_a_target_of_its_own_program() {
    assert!(concrete_admits_target_program(3, 3));
    assert!(!concrete_admits_target_program(3, 4));
}

#[test]
fn a_lexical_or_marked_this_is_the_deleted_marker() {
    assert_eq!(concrete_body_this(7, true), Value::DELETED.to_bits());
    assert_eq!(
        concrete_body_this(Value::DELETED.to_bits(), false),
        Value::DELETED.to_bits()
    );
    assert_eq!(concrete_body_this(7, false), 7);
}

#[test]
fn an_activating_entry_within_its_fixed_copies_is_plain_else_keeping_else_environment() {
    let plain = concrete_activation(true, false, true, false);
    assert!(plain.plain && !plain.keeping && !plain.environment);
    let keeping = concrete_activation(true, false, false, false);
    assert!(!keeping.plain && keeping.keeping && !keeping.environment);
    let forwarded = concrete_activation(false, true, true, false);
    assert!(!forwarded.plain && forwarded.keeping);
    let environment = concrete_activation(false, false, false, true);
    assert!(!environment.plain && !environment.keeping && environment.environment);
    let none = concrete_activation(false, false, true, false);
    assert!(!none.plain && !none.keeping && !none.environment);
}
