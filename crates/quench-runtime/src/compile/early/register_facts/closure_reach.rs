use super::super::*;

/// What functions and classes nested in a body may reach of its bindings, read without
/// resolving their own scopes: every name any of them assigns, and whether one may observe
/// the body's `arguments` binding itself (an arrow naming `arguments`, which is the
/// body's own) or bind dynamically (a direct eval).
#[derive(Default)]
pub(in crate::compile::early) struct ClosureReach<'a> {
    pub(in crate::compile::early) assigned: FxHashSet<&'a str>,
    /// Every name any of them references, its own bindings' included (an over-approximation of
    /// what it reads of the body's).
    pub(in crate::compile::early) referenced: FxHashSet<&'a str>,
    pub(in crate::compile::early) observes_arguments: bool,
    /// How many ordinary (non-arrow) functions enclose the visit: inside one, `arguments`
    /// is that function's own.
    pub(in crate::compile::early) ordinary_depth: u32,
}

impl<'a> AstVisitor<'a> for ClosureReach<'a> {
    fn interests(&self) -> AstInterests {
        AstInterests::visit(&[
            AstKind::IdentifierReference,
            AstKind::SimpleAssignmentTarget,
            AstKind::AssignmentTargetPropertyIdentifier,
            AstKind::CallExpression,
            AstKind::Function,
        ])
    }

    fn visit_identifier_reference(
        &mut self,
        identifier: &oxc_ast::ast::IdentifierReference<'a>,
    ) -> WalkControl {
        self.observes_arguments |= self.ordinary_depth == 0 && identifier.name == ARGUMENTS;
        self.referenced.insert(identifier.name.as_str());
        WalkControl::Continue
    }

    fn visit_simple_assignment_target(
        &mut self,
        target: &SimpleAssignmentTarget<'a>,
    ) -> WalkControl {
        if let SimpleAssignmentTarget::AssignmentTargetIdentifier(identifier) = target {
            self.assigned.insert(identifier.name.as_str());
        }
        WalkControl::Continue
    }

    fn visit_assignment_target_property_identifier(
        &mut self,
        property: &oxc_ast::ast::AssignmentTargetPropertyIdentifier<'a>,
    ) -> WalkControl {
        self.assigned.insert(property.binding.name.as_str());
        WalkControl::Continue
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) -> WalkControl {
        self.observes_arguments |= is_direct_eval_call(call);
        WalkControl::Continue
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) -> WalkControl {
        self.ordinary_depth += 1;
        ast_visit::walk_function(self, function, flags);
        self.ordinary_depth -= 1;
        WalkControl::Skip
    }
}
