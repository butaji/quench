use super::*;

/// The `var alias = arguments` declaration that makes `arguments` an alias: its end offset and
/// the alias name.
pub(super) fn alias_declaration<'a>(body: &'a [Statement<'_>]) -> Option<(u32, &'a str)> {
    body.iter().find_map(|statement| {
        let Statement::VariableDeclaration(declaration) = statement else {
            return None;
        };
        let [declarator] = declaration.declarations.as_slice() else {
            return None;
        };
        match (&declarator.id, &declarator.init) {
            (BindingPattern::BindingIdentifier(name), Some(Expression::Identifier(init)))
                if declaration.kind == VariableDeclarationKind::Var
                    && init.name == ARGUMENTS
                    && name.name != ARGUMENTS =>
            {
                Some((declarator.span.end, name.name.as_str()))
            }
            _ => None,
        }
    })
}
