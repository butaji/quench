use super::*;

pub(in crate::compile) fn collect_var_names(statements: &[Statement<'_>]) -> Vec<String> {
    let mut names = FxHashSet::default();
    collect_nested_vars(statements, &mut names);
    let mut names = names.into_iter().collect::<Vec<_>>();
    names.sort();
    names
}

pub(super) fn collect_nested_vars(statements: &[Statement<'_>], names: &mut FxHashSet<String>) {
    for statement in statements {
        collect_statement_vars(statement, names);
    }
}

/// The `var` names one statement declares, in any statement it nests, `var` heads included.
fn collect_statement_vars(statement: &Statement<'_>, names: &mut FxHashSet<String>) {
    if let Some(body) = single_body(statement) {
        collect_body_vars(body, names);
        return;
    }
    match statement {
        Statement::VariableDeclaration(declaration) => collect_var_declaration(declaration, names),
        Statement::BlockStatement(block) => collect_nested_vars(&block.body, names),
        Statement::IfStatement(statement) => collect_if_vars(statement, names),
        Statement::ForStatement(statement) => collect_for_vars(statement, names),
        Statement::ForInStatement(statement) => {
            collect_loop_vars(&statement.left, &statement.body, names)
        }
        Statement::ForOfStatement(statement) => {
            collect_loop_vars(&statement.left, &statement.body, names)
        }
        Statement::TryStatement(statement) => collect_try_vars(statement, names),
        Statement::SwitchStatement(statement) => collect_switch_vars(statement, names),
        _ => {}
    }
}

/// The one nested statement of a statement whose only body is that statement.
fn single_body<'s, 'a>(statement: &'s Statement<'a>) -> Option<&'s Statement<'a>> {
    match statement {
        Statement::WithStatement(statement) => Some(&statement.body),
        Statement::WhileStatement(statement) => Some(&statement.body),
        Statement::DoWhileStatement(statement) => Some(&statement.body),
        Statement::LabeledStatement(statement) => Some(&statement.body),
        _ => None,
    }
}

fn collect_body_vars(body: &Statement<'_>, names: &mut FxHashSet<String>) {
    collect_nested_vars(std::slice::from_ref(body), names);
}

fn collect_if_vars(statement: &oxc_ast::ast::IfStatement<'_>, names: &mut FxHashSet<String>) {
    collect_body_vars(&statement.consequent, names);
    if let Some(alternate) = &statement.alternate {
        collect_body_vars(alternate, names);
    }
}

fn collect_for_vars(statement: &oxc_ast::ast::ForStatement<'_>, names: &mut FxHashSet<String>) {
    if let Some(oxc_ast::ast::ForStatementInit::VariableDeclaration(declaration)) = &statement.init
    {
        collect_var_declaration(declaration, names);
    }
    collect_body_vars(&statement.body, names);
}

/// The `var` head of a `for-in` or `for-of` loop, then its body.
fn collect_loop_vars(
    left: &oxc_ast::ast::ForStatementLeft<'_>,
    body: &Statement<'_>,
    names: &mut FxHashSet<String>,
) {
    if let oxc_ast::ast::ForStatementLeft::VariableDeclaration(declaration) = left {
        collect_var_declaration(declaration, names);
    }
    collect_body_vars(body, names);
}

fn collect_switch_vars(
    statement: &oxc_ast::ast::SwitchStatement<'_>,
    names: &mut FxHashSet<String>,
) {
    for case in &statement.cases {
        collect_nested_vars(&case.consequent, names);
    }
}

fn collect_try_vars(statement: &oxc_ast::ast::TryStatement<'_>, names: &mut FxHashSet<String>) {
    collect_nested_vars(&statement.block.body, names);
    if let Some(handler) = &statement.handler {
        collect_nested_vars(&handler.body.body, names);
    }
    if let Some(finalizer) = &statement.finalizer {
        collect_nested_vars(&finalizer.body, names);
    }
}

pub(super) fn collect_var_declaration(
    declaration: &oxc_ast::ast::VariableDeclaration<'_>,
    names: &mut FxHashSet<String>,
) {
    if declaration.kind != VariableDeclarationKind::Var {
        return;
    }
    for item in &declaration.declarations {
        let mut declared = Vec::new();
        collect_pattern_names(&item.id, &mut declared);
        names.extend(declared);
    }
}

pub(in crate::compile) fn collect_pattern_names(
    pattern: &BindingPattern<'_>,
    names: &mut impl Extend<String>,
) {
    pattern_names(pattern, &mut |name| {
        names.extend(std::iter::once(name.to_string()))
    });
}

/// Calls `name` with each name `pattern` binds, borrowed from the source, in source order:
/// a nested rest element (`[...a]`, `{...r}`) binds its name too.
pub(in crate::compile) fn pattern_names<'a>(
    pattern: &BindingPattern<'a>,
    name: &mut impl FnMut(&'a str),
) {
    match pattern {
        BindingPattern::BindingIdentifier(identifier) => name(identifier.name.as_str()),
        BindingPattern::AssignmentPattern(pattern) => pattern_names(&pattern.left, name),
        BindingPattern::ArrayPattern(pattern) => {
            pattern
                .elements
                .iter()
                .flatten()
                .for_each(|element| pattern_names(element, name));
            if let Some(rest) = &pattern.rest {
                pattern_names(&rest.argument, name);
            }
        }
        BindingPattern::ObjectPattern(pattern) => {
            pattern
                .properties
                .iter()
                .for_each(|property| pattern_names(&property.value, name));
            if let Some(rest) = &pattern.rest {
                pattern_names(&rest.argument, name);
            }
        }
    }
}
