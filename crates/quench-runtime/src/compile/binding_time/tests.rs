use super::*;

fn fold(source: &str) -> Option<Constant> {
    let allocator = oxc_allocator::Allocator::default();
    let parsed =
        oxc_parser::Parser::new(&allocator, source, oxc_span::SourceType::script()).parse();
    let oxc_ast::ast::Statement::ExpressionStatement(statement) = &parsed.program.body[0]
    else {
        panic!("{source}")
    };
    expression(&statement.expression)
}

#[test]
fn binary_operators_fold_over_static_primitives() {
    assert!(matches!(fold("1 + 2"), Some(Constant::Number(value)) if value == 3.0));
    assert!(matches!(fold("true + 1"), Some(Constant::Number(value)) if value == 2.0));
    assert!(
        fold("undefined == null").is_none(),
        "`undefined` is a name, not a literal"
    );
    assert!(matches!(
        fold("null == void 0"),
        Some(Constant::Boolean(true))
    ));
    assert!(matches!(
        fold("null === void 0"),
        Some(Constant::Boolean(false))
    ));
    assert!(matches!(fold("1 === 'a'"), Some(Constant::Boolean(false))));
    assert!(matches!(fold("true == 1"), Some(Constant::Boolean(true))));
    assert!(matches!(fold("null == 0"), Some(Constant::Boolean(false))));
    assert!(matches!(fold("null < 1"), Some(Constant::Boolean(true))));
    assert!(
        matches!(fold("void 0 < 1"), Some(Constant::Boolean(false))),
        "NaN compares false"
    );
}

#[test]
fn coercing_operators_are_left_to_run_time() {
    assert!(
        fold("1 == '1'").is_none(),
        "a string operand converts at run time"
    );
    assert!(fold("1 in 2").is_none());
    assert!(fold("1 instanceof 2").is_none());
    assert!(fold("'a' - 1").is_none());
    assert!(fold("1n + 1").is_none());
}

#[test]
fn truthiness_of_static_tests_is_decided_at_compile_time() {
    let truthy = |source| fold(source).and_then(|value| to_boolean(&value));
    assert_eq!(truthy("1 < 2"), Some(true));
    assert_eq!(truthy("1 === 2"), Some(false));
    assert_eq!(truthy("null == void 0"), Some(true));
    assert_eq!(truthy("'' + ''"), Some(false));
    assert_eq!(truthy("x < 2"), None);
}
