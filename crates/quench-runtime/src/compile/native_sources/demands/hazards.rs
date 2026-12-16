use super::EVAL;
use crate::compile::ast_visit::{self, AstInterests, AstKind, AstVisitor, WalkControl};
use oxc_ast::ast::{
    AssignmentTargetPropertyProperty, BinaryExpression, BindingProperty, CallExpression,
    ComputedMemberExpression, Expression, IdentifierReference, NewExpression, Program, PropertyKey,
    StaticMemberExpression,
};
use oxc_semantic::{Scoping, SymbolId};
use oxc_syntax::operator::BinaryOperator;
use std::collections::HashSet;

const FUNCTION: &str = "Function";
const CONSTRUCTOR: &str = "constructor";
const REFLECT: &str = "Reflect";

#[derive(Clone, Copy)]
enum Hazard {
    Eval,
    Reflective,
}

fn named(name: &str) -> Option<Hazard> {
    match name {
        EVAL => Some(Hazard::Eval),
        FUNCTION | CONSTRUCTOR => Some(Hazard::Reflective),
        _ => None,
    }
}

pub(super) struct Hazards<'s> {
    scoping: &'s Scoping,
    numeric: HashSet<SymbolId>,
    pub(super) eval: Vec<u32>,
    pub(super) reflective: Vec<u32>,
    pub(super) computed: Vec<u32>,
}

impl<'s> Hazards<'s> {
    pub(super) fn analyze(
        program: &Program<'_>,
        scoping: &'s Scoping,
        numeric: HashSet<SymbolId>,
    ) -> Self {
        let mut hazards = Self {
            scoping,
            numeric,
            eval: Vec::new(),
            reflective: Vec::new(),
            computed: Vec::new(),
        };
        ast_visit::visit_program(&mut hazards, program);
        for sites in [
            &mut hazards.eval,
            &mut hazards.reflective,
            &mut hazards.computed,
        ] {
            sites.sort_unstable();
            sites.dedup();
        }
        hazards
    }

    /// A member key's hazard where the key names its property: literal names are exact, and a
    /// numeric literal or a numeric binding names an index. `None` where the key may be any
    /// name (a computed read, `a[c]`).
    fn literal_key(&self, key: &Expression<'_>) -> Option<Option<Hazard>> {
        match key.get_inner_expression() {
            Expression::StringLiteral(text) => Some(named(text.value.as_str())),
            Expression::NumericLiteral(_) | Expression::BigIntLiteral(_) => Some(None),
            Expression::TemplateLiteral(template) => {
                template.single_quasi().map(|text| named(text.as_str()))
            }
            Expression::Identifier(name)
                if name
                    .reference_id
                    .get()
                    .and_then(|id| self.scoping.get_reference(id).symbol_id())
                    .is_some_and(|symbol| self.numeric.contains(&symbol)) =>
            {
                Some(None)
            }
            _ => None,
        }
    }

    /// Whether a call or `new` of `callee` calls a computed read (`o[k]()`), which may reach
    /// any method, `constructor` included.
    fn calls_computed(&self, callee: &Expression<'_>) -> bool {
        matches!(
            callee.get_inner_expression(),
            Expression::ComputedMemberExpression(member) if self.literal_key(&member.expression).is_none()
        )
    }

    fn note(&mut self, hazard: Option<Hazard>, offset: u32) {
        match hazard {
            Some(Hazard::Eval) => self.eval.push(offset),
            Some(Hazard::Reflective) => self.reflective.push(offset),
            None => {}
        }
    }

    fn global_value(&self, name: &IdentifierReference<'_>) -> bool {
        name.reference_id
            .get()
            .map(|id| self.scoping.get_reference(id))
            .is_some_and(|reference| {
                reference.is_value()
                    && !reference.flags().is_value_as_type()
                    && reference.symbol_id().is_none()
            })
    }

    fn key(&mut self, key: &PropertyKey<'_>, computed: bool, offset: u32) {
        let hazard = match key.static_name() {
            Some(name) => named(&name),
            None => computed.then_some(Hazard::Reflective),
        };
        self.note(hazard, offset);
    }
}

impl<'a> AstVisitor<'a> for Hazards<'_> {
    fn interests(&self) -> AstInterests {
        AstInterests::visit(&[
            AstKind::IdentifierReference,
            AstKind::StaticMemberExpression,
            AstKind::ComputedMemberExpression,
            AstKind::CallExpression,
            AstKind::NewExpression,
            AstKind::BindingProperty,
            AstKind::AssignmentTargetPropertyProperty,
            AstKind::BinaryExpression,
        ])
    }

    fn visit_identifier_reference(&mut self, name: &IdentifierReference<'a>) -> WalkControl {
        if self.global_value(name) {
            let hazard = match name.name.as_str() {
                EVAL => Some(Hazard::Eval),
                FUNCTION | REFLECT => Some(Hazard::Reflective),
                _ => None,
            };
            self.note(hazard, name.span.start);
        }
        WalkControl::Continue
    }

    fn visit_static_member_expression(&mut self, member: &StaticMemberExpression<'a>) -> WalkControl {
        self.note(named(member.property.name.as_str()), member.span.start);
        WalkControl::Continue
    }

    fn visit_computed_member_expression(
        &mut self,
        member: &ComputedMemberExpression<'a>,
    ) -> WalkControl {
        // A literal key names its property (`o["eval"]`); a numeric key, or a binding that only
        // ever holds numbers (`NumericBindings`), is an index; any other key is a computed read
        // (`a[c]`), which is no dynamic source unless it is called.
        match self.literal_key(&member.expression) {
            Some(hazard) => self.note(hazard, member.span.start),
            None => self.computed.push(member.span.start),
        }
        WalkControl::Continue
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) -> WalkControl {
        if self.calls_computed(&call.callee) {
            self.note(Some(Hazard::Reflective), call.span.start);
        }
        WalkControl::Continue
    }

    fn visit_new_expression(&mut self, call: &NewExpression<'a>) -> WalkControl {
        if self.calls_computed(&call.callee) {
            self.note(Some(Hazard::Reflective), call.span.start);
        }
        WalkControl::Continue
    }

    fn visit_binding_property(&mut self, property: &BindingProperty<'a>) -> WalkControl {
        self.key(&property.key, property.computed, property.span.start);
        WalkControl::Continue
    }

    fn visit_assignment_target_property_property(
        &mut self,
        property: &AssignmentTargetPropertyProperty<'a>,
    ) -> WalkControl {
        self.key(&property.name, property.computed, property.span.start);
        WalkControl::Continue
    }

    fn visit_binary_expression(&mut self, expression: &BinaryExpression<'a>) -> WalkControl {
        let type_test = expression.operator == BinaryOperator::Instanceof
            && matches!(
                expression.right.get_inner_expression(),
                Expression::Identifier(name) if name.name == FUNCTION
            );
        if type_test {
            ast_visit::visit_expression(self, &expression.left);
            WalkControl::Skip
        } else {
            WalkControl::Continue
        }
    }
}
