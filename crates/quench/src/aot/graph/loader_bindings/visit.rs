use super::{Constraint, LoaderBindings, Origin};
use oxc_ast::ast::{AssignmentExpression, AssignmentTarget, BindingPattern, VariableDeclarator};
use oxc_ast_visit::{Visit, walk};
use oxc_syntax::operator::AssignmentOperator;

impl<'a> Visit<'a> for LoaderBindings<'_> {
    fn visit_variable_declarator(&mut self, declaration: &VariableDeclarator<'a>) {
        if let BindingPattern::BindingIdentifier(name) = &declaration.id {
            if let Some(binding) = name.symbol_id.get() {
                // Top-level var declarations share the CommonJS wrapper's
                // parameters; a nested lexical shadow has a different symbol.
                if self.commonjs
                    && self.scoping.get_root_binding(name.name) == Some(binding)
                    && self
                        .scoping
                        .symbol_flags(binding)
                        .is_function_scoped_declaration()
                {
                    let origin = match name.name.as_str() {
                        "require" => Some(Origin::RequireCurrent),
                        "module" => Some(Origin::ModuleRecord),
                        _ => None,
                    };
                    if let Some(origin) = origin {
                        self.origins.entry(binding).or_default().insert(origin);
                    }
                }
                if let Some(value) = declaration
                    .init
                    .as_ref()
                    .and_then(|value| self.expression(value))
                {
                    self.constraints.push(Constraint { binding, value });
                }
            }
        }
        walk::walk_variable_declarator(self, declaration);
    }
    fn visit_assignment_expression(&mut self, assignment: &AssignmentExpression<'a>) {
        if assignment.operator == AssignmentOperator::Assign {
            if let AssignmentTarget::AssignmentTargetIdentifier(name) = &assignment.left {
                if let (Some(Some(binding)), Some(value)) =
                    (self.symbol(name), self.expression(&assignment.right))
                {
                    self.constraints.push(Constraint { binding, value });
                }
            }
        }
        walk::walk_assignment_expression(self, assignment);
    }
}
