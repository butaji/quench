//! The left side of a for loop: what each iteration binds, and the test of a plain binding pattern.

use super::*;

impl FunctionCompiler<'_, '_> {
    /// Whether each value a for-of loop over `left` takes goes only to an array pattern that
    /// binds names: `const`, `let` or `var` of one plain array pattern of names and holes,
    /// with no rest. The pattern reads the value and nothing keeps it, so a step may yield the
    /// one shared entry pair (`Vm::iterator_item_value`); the loop marks its
    /// `RequireIteratorResult` with that.
    pub(super) fn value_only_to_array_pattern(left: &ForStatementLeft<'_>) -> bool {
        let ForStatementLeft::VariableDeclaration(declaration) = left else {
            return false;
        };
        if super::disposal::disposes(declaration.kind) || declaration.declarations.len() != 1 {
            return false;
        }
        let BindingPattern::ArrayPattern(array) = &declaration.declarations[0].id else {
            return false;
        };
        array.rest.is_none()
            && !array.elements.is_empty()
            && array
                .elements
                .iter()
                .all(|element| matches!(element, None | Some(BindingPattern::BindingIdentifier(_))))
    }

    pub(super) fn push_iteration_scope(&mut self, left: &ForStatementLeft<'_>) -> bool {
        let ForStatementLeft::VariableDeclaration(declaration) = left else {
            return false;
        };
        if declaration.kind == VariableDeclarationKind::Var {
            return false;
        }
        let mut scope = FxHashMap::default();
        let mut immutable = FxHashSet::default();
        self.map_declaration_lexicals(declaration, &mut scope, &mut immutable);
        self.push_immutable_lexical_bindings(scope, immutable);
        self.initialize_lexical_scope();
        true
    }

    pub(super) fn bind_iteration_left(&mut self, left: &ForStatementLeft<'_>, value: Register) {
        match left {
            ForStatementLeft::VariableDeclaration(declaration)
                if declaration.declarations.len() == 1 =>
            {
                let value = match declaration.kind {
                    VariableDeclarationKind::Using | VariableDeclarationKind::AwaitUsing => {
                        let asynchronous = declaration.kind == VariableDeclarationKind::AwaitUsing;
                        let stack = self.ensure_disposable_stack(asynchronous);
                        let method = if asynchronous { "useAsync" } else { "use" };
                        self.call_disposable_method(stack, method, value)
                    }
                    _ => value,
                };
                self.bind_pattern(&declaration.declarations[0].id, value);
            }
            _ => {
                if let Some(target) = left.as_assignment_target() {
                    self.assign_pattern(target, value);
                } else {
                    self.owner
                        .reject(left.span(), "iteration assignment target unsupported");
                }
            }
        }
    }
}

/// The name a for-in's left side binds each key to, where it is one identifier (`for (k in o)`,
/// `for (const k in o)`).
pub(super) fn iteration_key_name<'s>(left: &'s ForStatementLeft<'_>) -> Option<&'s str> {
    match left {
        ForStatementLeft::VariableDeclaration(declaration) => {
            match declaration.declarations.as_slice() {
                [declarator] => match &declarator.id {
                    BindingPattern::BindingIdentifier(name) => Some(name.name.as_str()),
                    _ => None,
                },
                _ => None,
            }
        }
        ForStatementLeft::AssignmentTargetIdentifier(name) => Some(name.name.as_str()),
        _ => None,
    }
}
