use super::*;

/// The lexical declarations of a body statement, kept apart from the lowering passes.
/// The names a body statement declares lexically and their kind, or `None` for a statement
/// that declares none lexically (a `var`).
pub(super) fn lexical_names(
    statement: &Statement<'_>,
) -> Option<(Vec<String>, LexicalBindingKind)> {
    let Some(declaration) = variable_declaration_of(statement) else {
        let class_name = class_declaration_of(statement)
            .and_then(|class| class.id.as_ref())
            .map(|identifier| identifier.name.to_string());
        return Some((
            class_name.into_iter().collect(),
            LexicalBindingKind::Mutable,
        ));
    };
    if !is_lexical_binding_declaration(declaration.kind) {
        return None;
    }
    let mut names = Vec::new();
    for item in &declaration.declarations {
        early::collect_pattern_names(&item.id, &mut names);
    }
    let kind = if is_immutable_binding_declaration(declaration.kind) {
        LexicalBindingKind::Immutable
    } else {
        LexicalBindingKind::Mutable
    };
    Some((names, kind))
}

/// The variable declaration a statement is, directly or as an export.
fn variable_declaration_of<'a, 'b>(
    statement: &'b Statement<'a>,
) -> Option<&'b VariableDeclaration<'a>> {
    match statement {
        Statement::VariableDeclaration(declaration) => Some(declaration.as_ref()),
        Statement::ExportDeclaration(export) => match &export.declaration {
            Declaration::VariableDeclaration(declaration) => Some(declaration.as_ref()),
            _ => None,
        },
        _ => None,
    }
}

/// The class declaration a statement is, directly, as an export or as a default export.
fn class_declaration_of<'a, 'b>(statement: &'b Statement<'a>) -> Option<&'b Class<'a>> {
    match statement {
        Statement::ClassDeclaration(class) => Some(class.as_ref()),
        Statement::ExportDeclaration(export) => match &export.declaration {
            Declaration::ClassDeclaration(class) => Some(class.as_ref()),
            _ => None,
        },
        Statement::ExportDefaultDeclaration(export) => match &export.declaration {
            oxc_ast::ast::ExportDefaultDeclarationKind::ClassDeclaration(class) => {
                Some(class.as_ref())
            }
            _ => None,
        },
        _ => None,
    }
}
