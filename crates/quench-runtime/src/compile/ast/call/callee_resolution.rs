//! Call expression compilation: callee resolution.

use super::*;

impl FunctionCompiler<'_, '_> {
    pub(in crate::compile::ast) fn static_member_callee(
        &mut self,
        member: &StaticMemberExpression<'_>,
    ) -> (Register, Register) {
        if matches!(&member.object, Expression::Super(_)) {
            let callee = self.static_member(member);
            return (callee, self.load_this_value());
        }
        let receiver = match member.object.without_parentheses() {
            Expression::RegExpLiteral(literal)
                if matches!(member.property.name.as_str(), "test" | "exec") =>
            {
                self.regexp_literal(literal, true)
            }
            _ => self.expression(&member.object),
        };
        let (callee, end) = if member.optional {
            let (callee, end, jump) = self.emit_optional_prefix(receiver);
            self.patch_instruction(jump, self.code.len() as u32);
            (callee, end)
        } else {
            (self.reg(), None)
        };
        let atom = self.owner.atom(member.property.name.as_str());
        let cache = self.owner.cache_site();
        let source = self.static_access_source_offset(member);
        self.with_source_offset(source, |compiler| {
            compiler.emit(
                Op::GetField,
                callee,
                Register::from_raw(FieldBase::register(receiver).0),
                Register::from_raw(cache),
                atom.raw(),
            )
        });
        if let Some(end) = end {
            self.patch(end);
        }
        (callee, receiver)
    }

    pub(in crate::compile::ast) fn computed_member_callee(
        &mut self,
        member: &ComputedMemberExpression<'_>,
    ) -> (Register, Register) {
        if matches!(&member.object, Expression::Super(_)) {
            let callee = self.computed_member(member);
            return (callee, self.load_this_value());
        }
        let receiver = self.expression(&member.object);
        let (callee, end) = if member.optional {
            let (callee, end, jump) = self.emit_optional_prefix(receiver);
            self.patch_instruction(jump, self.code.len() as u32);
            (callee, end)
        } else {
            (self.reg(), None)
        };
        let source = self.computed_access_source_offset(member);
        self.with_source_offset(source, |compiler| {
            compiler.computed_callee_read(callee, receiver, &member.expression)
        });
        if let Some(end) = end {
            self.patch(end);
        }
        (callee, receiver)
    }

    pub(in crate::compile::ast) fn private_field_callee(
        &mut self,
        member: &PrivateFieldExpression<'_>,
    ) -> (Register, Register) {
        let receiver = self.expression(&member.object);
        let (callee, end) = if member.optional {
            let (callee, end, jump) = self.emit_optional_prefix(receiver);
            self.patch_instruction(jump, self.code.len() as u32);
            (callee, end)
        } else {
            (self.reg(), None)
        };
        let atom = self.owner.private_name_atom(member.field.span);
        let cache = self.owner.cache_site();
        self.with_source_offset(member.field.span.start, |compiler| {
            compiler.emit(
                Op::GetField,
                callee,
                Register::from_raw(FieldBase::register(receiver).0),
                Register::from_raw(cache),
                atom.raw(),
            )
        });
        if let Some(end) = end {
            self.patch(end);
        }
        (callee, receiver)
    }

    pub(crate) fn callee(&mut self, value: &Expression<'_>) -> (Register, Register) {
        match value {
            Expression::Super(_) => {
                let callee = self.super_constructor();
                let this = self.literal(Constant::Undefined);
                (callee, this)
            }
            Expression::StaticMemberExpression(item) => self.static_member_callee(item),
            Expression::PrivateFieldExpression(item) => self.private_field_callee(item),
            Expression::ChainExpression(item) => self.chain_callee(&item.expression),
            // Parentheses and TypeScript's type-only wrappers keep the reference: `(obj.m)()`
            // and `obj.m!()` call with `this` = `obj`.
            Expression::ParenthesizedExpression(_)
            | Expression::TSAsExpression(_)
            | Expression::TSSatisfiesExpression(_)
            | Expression::TSTypeAssertion(_)
            | Expression::TSNonNullExpression(_)
            | Expression::TSInstantiationExpression(_) => {
                self.callee(super::super::super::binding_time::evaluated(value))
            }
            Expression::ComputedMemberExpression(item) => self.computed_member_callee(item),
            Expression::Identifier(identifier) => {
                let atom = self.owner.atom(identifier.name.as_str());
                if let Some(callee) = self.static_atom_reference(atom) {
                    return (callee, self.undefined_register());
                }
                // A by-name callee may resolve through a with object, which becomes `this`.
                let this = self.literal(Constant::Undefined);
                let callee = self.load_atom_reference(atom, Some(this));
                (callee, this)
            }
            _ => {
                let callee = self.expression(value);
                (callee, self.undefined_register())
            }
        }
    }

    /// `arguments`, where `regexp_callee` names the callee register of a call whose first
    /// argument is a regexp literal that may share its object (`regexp_argument_call`).
    pub(super) fn arguments_with_regexp_callee(
        &mut self,
        values: &[Argument<'_>],
        regexp_callee: Option<Register>,
    ) -> (Register, u16) {
        // Reserve the contiguous ABI argument window first, then compute each argument straight
        // into its slot. The expressions' temporaries are allocated past the window, so they
        // never occupy a slot of it. A primitive literal has no evaluation effect and loads
        // into its slot as a constant.
        let expressions = self.argument_expressions(values);
        let base = self.regs.next_reg;
        let targets: Vec<_> = (0..expressions.len()).map(|_| self.reg()).collect();
        let count = targets.len() as u16;
        for (index, (expression, target)) in expressions.into_iter().zip(targets).enumerate() {
            if index == 0
                && let (Expression::RegExpLiteral(literal), Some(callee)) =
                    (expression, regexp_callee)
            {
                let value = self.regexp_argument_literal(literal, callee);
                if value != target {
                    self.emit(Op::Move, target, value, Register::from_raw(0), 0);
                }
                continue;
            }
            match Self::primitive_literal(expression) {
                Some(constant) => {
                    let id = self.owner.constant(constant);
                    self.emit(
                        Op::LoadConst,
                        target,
                        Register::from_raw(0),
                        Register::from_raw(0),
                        id,
                    );
                }
                None => self.expression_into(expression, target),
            }
        }
        // The arguments' temporaries are dead once their values sit in the window.
        self.regs.next_reg = base.offset(count);
        (base, count)
    }

    /// The expression of each argument in order; a spread argument is rejected and left out.
    fn argument_expressions<'v, 'a>(
        &mut self,
        values: &'v [Argument<'a>],
    ) -> Vec<&'v Expression<'a>> {
        values
            .iter()
            .filter_map(|argument| {
                let Some(expression) = argument.as_expression() else {
                    self.owner
                        .reject(argument.span(), "spread arguments unsupported");
                    return None;
                };
                Some(expression)
            })
            .collect::<Vec<_>>()
    }
}
