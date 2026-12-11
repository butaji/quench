use super::*;

pub(super) fn validate_strict_statements(
    statements: &[Statement<'_>],
    inherited_strict: bool,
) -> Option<String> {
    statements
        .iter()
        .find_map(|statement| validate_statement(statement, inherited_strict))
}

/// The early error of one statement, if it has one, and of the statements it nests.
fn validate_statement(statement: &Statement<'_>, inherited_strict: bool) -> Option<String> {
    match statement {
        Statement::WithStatement(_) if inherited_strict => {
            return Some("SyntaxError: with statement is not allowed in strict mode".into());
        }
        Statement::FunctionDeclaration(function)
            if inherited_strict
                && function
                    .id
                    .as_ref()
                    .is_some_and(|identifier| strict_reserved(identifier.name.as_str())) =>
        {
            return Some("SyntaxError: strict-reserved function name".into());
        }
        Statement::VariableDeclaration(declaration) if inherited_strict => {
            return reserved_binding_error(declaration);
        }
        Statement::FunctionDeclaration(function) => {
            return function_body_error(function, inherited_strict);
        }
        Statement::TryStatement(statement) => {
            return validate_try(statement, inherited_strict);
        }
        Statement::ExpressionStatement(statement) => {
            if let Some(error) = validate_strict_expression(&statement.expression, inherited_strict)
            {
                return Some(error);
            }
        }
        _ => {}
    }
    None
}

/// The early error of a strict declaration whose bindings name a reserved word, if any.
fn reserved_binding_error(declaration: &oxc_ast::ast::VariableDeclaration<'_>) -> Option<String> {
    let mut names = Vec::new();
    for item in &declaration.declarations {
        collect_pattern_names(&item.id, &mut names);
    }
    names
        .iter()
        .any(|name| strict_reserved(name))
        .then(|| "SyntaxError: strict-reserved binding identifier".into())
}

/// The early error of a function declaration's body, strict if the function is.
fn function_body_error(
    function: &oxc_ast::ast::Function<'_>,
    inherited_strict: bool,
) -> Option<String> {
    let body = function.body.as_ref()?;
    let strict = inherited_strict
        || body
            .directives
            .iter()
            .any(|directive| directive.directive == "use strict");
    validate_strict_statements(&body.statements, strict)
}

/// The early error of a `try` statement's blocks, catch parameter and finalizer.
fn validate_try(
    statement: &oxc_ast::ast::TryStatement<'_>,
    inherited_strict: bool,
) -> Option<String> {
    if let Some(error) = validate_strict_statements(&statement.block.body, inherited_strict) {
        return Some(error);
    }
    if let Some(handler) = &statement.handler {
        if inherited_strict && let Some(parameter) = &handler.param {
            let mut names = Vec::new();
            collect_pattern_names(&parameter.pattern, &mut names);
            if names.iter().any(|name| strict_reserved(name)) {
                return Some("SyntaxError: strict-reserved catch binding identifier".into());
            }
        }
        if let Some(error) = validate_strict_statements(&handler.body.body, inherited_strict) {
            return Some(error);
        }
    }
    if let Some(finalizer) = &statement.finalizer
        && let Some(error) = validate_strict_statements(&finalizer.body, inherited_strict)
    {
        return Some(error);
    }
    None
}
