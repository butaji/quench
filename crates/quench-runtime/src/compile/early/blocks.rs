use super::*;

pub(super) fn validate_nested(statements: &[Statement<'_>], strict: bool) -> Option<String> {
    statements
        .iter()
        .find_map(|statement| validate_statement(statement, strict))
}

/// The first early error of one nested statement, in source order.
fn validate_statement(statement: &Statement<'_>, strict: bool) -> Option<String> {
    match statement {
        Statement::BlockStatement(block) => validate_block(&block.body, strict),
        Statement::IfStatement(statement) => validate_if(statement, strict),
        Statement::WhileStatement(statement) => validate_loop_body(&statement.body, strict),
        Statement::DoWhileStatement(statement) => validate_loop_body(&statement.body, strict),
        Statement::ForStatement(statement) => validate_loop_body(&statement.body, strict),
        Statement::ForInStatement(statement) => validate_loop_body(&statement.body, strict),
        Statement::ForOfStatement(statement) => validate_loop_body(&statement.body, strict),
        Statement::FunctionDeclaration(function) => validate_function_body(function, strict),
        Statement::TryStatement(statement) => validate_try(statement, strict),
        _ => None,
    }
}

fn validate_if(statement: &oxc_ast::ast::IfStatement<'_>, strict: bool) -> Option<String> {
    validate_nested(std::slice::from_ref(&statement.consequent), strict).or_else(|| {
        statement
            .alternate
            .as_ref()
            .and_then(|alternate| validate_nested(std::slice::from_ref(alternate), strict))
    })
}

fn validate_function_body(function: &Function<'_>, strict: bool) -> Option<String> {
    let body = function.body.as_ref()?;
    let strict = strict
        || body
            .directives
            .iter()
            .any(|directive| directive.directive == "use strict");
    validate_nested(&body.statements, strict)
}

fn validate_try(statement: &oxc_ast::ast::TryStatement<'_>, strict: bool) -> Option<String> {
    validate_nested(&statement.block.body, strict)
        .or_else(|| {
            statement
                .handler
                .as_ref()
                .and_then(|handler| validate_block(&handler.body.body, strict))
        })
        .or_else(|| {
            statement
                .finalizer
                .as_ref()
                .and_then(|finalizer| validate_block(&finalizer.body, strict))
        })
}

pub(super) fn validate_loop_body(body: &Statement<'_>, strict: bool) -> Option<String> {
    if matches!(body, Statement::FunctionDeclaration(_)) {
        return Some("SyntaxError: function declaration is not a loop body".into());
    }
    validate_nested(std::slice::from_ref(body), strict)
}

/// V8's report for a lexical declaration that repeats a name in its block.
pub(super) const DUPLICATE_LEXICAL_DECLARATION: &str = "SyntaxError: duplicate lexical declaration";

pub(super) fn validate_block(statements: &[Statement<'_>], strict: bool) -> Option<String> {
    let Some((lexical, mut variables)) = block_bindings(statements, strict) else {
        return Some(DUPLICATE_LEXICAL_DECLARATION.into());
    };
    collect_nested_vars(statements, &mut variables);
    if lexical.iter().any(|name| variables.contains(name)) {
        return Some("SyntaxError: block lexical declaration conflicts with var".into());
    }
    validate_nested(statements, strict)
}

/// The lexically declared and var-declared names of a block's own statements, or `None` at
/// the first lexical name declared twice.
fn block_bindings(
    statements: &[Statement<'_>],
    strict: bool,
) -> Option<(FxHashSet<String>, FxHashSet<String>)> {
    let mut lexical = FxHashSet::default();
    let mut functions = FxHashSet::default();
    let mut variables = FxHashSet::default();
    for statement in statements {
        if !declare_block_statement(
            statement,
            strict,
            (&mut lexical, &mut functions, &mut variables),
        ) {
            return None;
        }
    }
    Some((lexical, variables))
}

fn declare_block_statement(
    statement: &Statement<'_>,
    strict: bool,
    (lexical, functions, variables): (
        &mut FxHashSet<String>,
        &mut FxHashSet<String>,
        &mut FxHashSet<String>,
    ),
) -> bool {
    match statement {
        Statement::VariableDeclaration(declaration)
            if declaration.kind == VariableDeclarationKind::Var =>
        {
            for item in &declaration.declarations {
                collect_pattern_names(&item.id, variables);
            }
            true
        }
        Statement::VariableDeclaration(declaration) => declare_lexical_names(declaration, lexical),
        Statement::ClassDeclaration(class) => class
            .id
            .as_ref()
            .is_none_or(|identifier| lexical.insert(identifier.name.to_string())),
        Statement::FunctionDeclaration(function) => {
            declare_function_name(function, strict, (lexical, functions))
        }
        _ => true,
    }
}

/// Declares a lexical declaration's names, `false` at one already declared.
fn declare_lexical_names(
    declaration: &oxc_ast::ast::VariableDeclaration<'_>,
    lexical: &mut FxHashSet<String>,
) -> bool {
    declaration.declarations.iter().all(|item| {
        let mut names = Vec::new();
        collect_pattern_names(&item.id, &mut names);
        names.into_iter().all(|name| lexical.insert(name))
    })
}

/// Declares a function declaration's name: a repeated one is an error in strict code, or when
/// it is not a sloppy repeat of another function.
fn declare_function_name(
    function: &Function<'_>,
    strict: bool,
    (lexical, functions): (&mut FxHashSet<String>, &mut FxHashSet<String>),
) -> bool {
    let Some(identifier) = &function.id else {
        return true;
    };
    let name = identifier.name.to_string();
    if !lexical.insert(name.clone()) && (strict || !functions.contains(&name)) {
        return false;
    }
    functions.insert(name);
    true
}
