//! Literal inputs to host-owned global Script operations. This is conservative
//! source staging, not permission to replace a call or its coercion behavior.

use super::NativeSourceKey;
use crate::compile::ast_visit::{self, AstInterests, AstKind, AstVisitor, WalkControl};
use oxc_ast::ast::*;
use oxc_semantic::Scoping;

pub(super) fn sources(
    program: &Program<'_>,
    scoping: &Scoping,
    specialized: bool,
    calls: &[(String, String)],
) -> Vec<NativeSourceKey> {
    if calls.is_empty() {
        return Vec::new();
    }
    let mut discovery = Discovery {
        scoping,
        calls,
        specialized,
        requests: Vec::new(),
    };
    ast_visit::visit_program(&mut discovery, program);
    discovery.requests
}

struct Discovery<'s> {
    scoping: &'s Scoping,
    calls: &'s [(String, String)],
    specialized: bool,
    requests: Vec<NativeSourceKey>,
}

impl<'a> AstVisitor<'a> for Discovery<'_> {
    fn interests(&self) -> AstInterests {
        AstInterests::visit(&[AstKind::CallExpression])
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) -> WalkControl {
        if let Expression::StaticMemberExpression(member) = call.callee.get_inner_expression()
            && let Expression::Identifier(global) = member.object.get_inner_expression()
            && let Some(reference) = global.reference_id.get()
            && self.scoping.get_reference(reference).symbol_id().is_none()
            && self.calls.iter().any(|(object, method)| {
                object == global.name.as_str() && method == member.property.name.as_str()
            })
            && let Some(argument) = call.arguments.first().and_then(Argument::as_expression)
            && let Expression::StringLiteral(source) = argument.get_inner_expression()
        {
            self.requests.push(NativeSourceKey::global_script(
                self.specialized,
                source.value.as_str(),
            ));
        }
        WalkControl::Continue
    }
}
