use super::*;

pub(super) struct StrictRestrictedAssignmentEarlyError {
    pub(super) strict: bool,
    pub(super) found: Option<&'static str>,
}

impl StrictRestrictedAssignmentEarlyError {
    pub(super) fn restricted_target(target: &SimpleAssignmentTarget<'_>) -> Option<&'static str> {
        let SimpleAssignmentTarget::AssignmentTargetIdentifier(identifier) = target else {
            return None;
        };
        Self::restricted_name(identifier.name.as_str())
    }

    pub(super) fn restricted_name(name: &str) -> Option<&'static str> {
        match name {
            "eval" => Some("eval"),
            "arguments" => Some("arguments"),
            _ => None,
        }
    }
}

/// The name `x` of a function body's `var x = arguments;` alias whose every use reads
/// `x.length` or `x[key]`, so each read may read the `arguments` binding itself: the
/// declaration is a top-level statement before every use, it is `x`'s only binding, and
/// nothing writes `x` or `arguments`. The body makes no closure, enters no `with` and calls
/// no direct eval, which could reach either binding another way.
pub(in crate::compile) fn arguments_alias<'a>(
    params: Option<&FormalParameters<'a>>,
    body: &[Statement<'a>],
) -> Option<String> {
    let (declared_at, alias) = alias_declaration(body)?;
    let mut uses = AliasUses {
        alias,
        declared_at,
        bindings: 0,
        references: 0,
        reads: 0,
        safe: true,
    };
    if let Some(params) = params {
        uses.safe &= !ast_visit::visit_formal_parameters(&mut uses, params);
    }
    for statement in body {
        if !uses.safe {
            break;
        }
        uses.safe &= !ast_visit::visit_statement(&mut uses, statement);
    }
    (uses.safe && uses.bindings == 1 && uses.references == uses.reads).then(|| alias.to_owned())
}

pub(crate) const ARGUMENTS: &str = "arguments"; // AUDIT(TOD-2540 #36) open work order (do it, then delete this comment; never delete it unfixed): Make this the fixed well-known atom id for arguments; the compiler sets uses_arguments and contains_with so no string compare is needed.

pub(super) struct AliasUses<'s> {
    pub(super) alias: &'s str,
    pub(super) declared_at: u32,
    pub(super) bindings: usize,
    pub(super) references: usize,
    pub(super) reads: usize,
    pub(super) safe: bool,
}

impl AliasUses<'_> {
    /// Whether `expression` is `alias.length` or `alias[key]`, outside an optional chain.
    pub(super) fn alias_read(&self, expression: &Expression<'_>) -> bool {
        let object = match expression {
            Expression::StaticMemberExpression(member) if !member.optional => &member.object,
            Expression::ComputedMemberExpression(member) if !member.optional => &member.object,
            _ => return false,
        };
        matches!(object, Expression::Identifier(name) if name.name == self.alias)
    }
}

impl<'a> AstVisitor<'a> for AliasUses<'_> {
    fn interests(&self) -> AstInterests {
        AstInterests::visit(&[
            AstKind::Expression,
            AstKind::IdentifierReference,
            AstKind::BindingIdentifier,
            AstKind::SimpleAssignmentTarget,
            AstKind::CallExpression,
            AstKind::NewExpression,
            AstKind::TaggedTemplateExpression,
            AstKind::UnaryExpression,
        ])
        .with_stop(AstMask::NESTED_SCOPES.or(AstMask::of(&[AstKind::WithStatement])))
    }

    fn visit_expression(&mut self, expression: &Expression<'a>) -> WalkControl {
        if self.alias_read(expression) {
            self.reads += 1;
        }
        WalkControl::Continue
    }

    fn visit_identifier_reference(
        &mut self,
        identifier: &oxc_ast::ast::IdentifierReference<'a>,
    ) -> WalkControl {
        if identifier.name == self.alias {
            self.references += 1;
            self.safe &= identifier.span.start > self.declared_at;
        }
        WalkControl::stop_if(!self.safe)
    }

    fn visit_binding_identifier(
        &mut self,
        identifier: &oxc_ast::ast::BindingIdentifier<'a>,
    ) -> WalkControl {
        self.bindings += usize::from(identifier.name == self.alias);
        self.safe &= identifier.name != ARGUMENTS;
        WalkControl::stop_if(!self.safe)
    }

    fn visit_simple_assignment_target(
        &mut self,
        target: &SimpleAssignmentTarget<'a>,
    ) -> WalkControl {
        if let SimpleAssignmentTarget::AssignmentTargetIdentifier(name) = target {
            self.safe &= name.name != self.alias && name.name != ARGUMENTS;
        }
        WalkControl::stop_if(!self.safe)
    }

    // A read as a callee binds `this` to the object, and `delete` writes it.
    fn visit_call_expression(&mut self, call: &CallExpression<'a>) -> WalkControl {
        self.safe &= !self.alias_read(&call.callee) && !is_direct_eval_call(call);
        WalkControl::stop_if(!self.safe)
    }

    fn visit_new_expression(&mut self, new: &oxc_ast::ast::NewExpression<'a>) -> WalkControl {
        self.safe &= !self.alias_read(&new.callee);
        WalkControl::stop_if(!self.safe)
    }

    fn visit_tagged_template_expression(
        &mut self,
        tagged: &oxc_ast::ast::TaggedTemplateExpression<'a>,
    ) -> WalkControl {
        self.safe &= !self.alias_read(&tagged.tag);
        WalkControl::stop_if(!self.safe)
    }

    fn visit_unary_expression(&mut self, unary: &UnaryExpression<'a>) -> WalkControl {
        self.safe &= unary.operator != oxc_syntax::operator::UnaryOperator::Delete
            || !self.alias_read(&unary.argument);
        WalkControl::stop_if(!self.safe)
    }
}
