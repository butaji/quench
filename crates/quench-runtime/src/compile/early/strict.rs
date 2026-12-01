use super::*;

pub(super) fn validate_strict_statements(
    statements: &[Statement<'_>],
    inherited_strict: bool,
) -> Option<String> {
    for statement in statements {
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
                let mut names = Vec::new();
                for item in &declaration.declarations {
                    collect_pattern_names(&item.id, &mut names);
                }
                if names.iter().any(|name| strict_reserved(name)) {
                    return Some("SyntaxError: strict-reserved binding identifier".into());
                }
            }
            Statement::FunctionDeclaration(function) => {
                if let Some(body) = &function.body {
                    let strict = inherited_strict
                        || body
                            .directives
                            .iter()
                            .any(|directive| directive.directive == "use strict");
                    if let Some(error) = validate_strict_statements(&body.statements, strict) {
                        return Some(error);
                    }
                }
            }
            Statement::TryStatement(statement) => {
                if let Some(error) =
                    validate_strict_statements(&statement.block.body, inherited_strict)
                {
                    return Some(error);
                }
                if let Some(handler) = &statement.handler {
                    if inherited_strict && let Some(parameter) = &handler.param {
                        let mut names = Vec::new();
                        collect_pattern_names(&parameter.pattern, &mut names);
                        if names.iter().any(|name| strict_reserved(name)) {
                            return Some(
                                "SyntaxError: strict-reserved catch binding identifier".into(),
                            );
                        }
                    }
                    if let Some(error) =
                        validate_strict_statements(&handler.body.body, inherited_strict)
                    {
                        return Some(error);
                    }
                }
                if let Some(finalizer) = &statement.finalizer
                    && let Some(error) =
                        validate_strict_statements(&finalizer.body, inherited_strict)
                {
                    return Some(error);
                }
            }
            Statement::ExpressionStatement(statement) => {
                if let Some(error) =
                    validate_strict_expression(&statement.expression, inherited_strict)
                {
                    return Some(error);
                }
            }
            _ => {}
        }
    }
    None
}
