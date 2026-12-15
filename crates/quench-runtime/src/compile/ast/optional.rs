use super::*;
use crate::bytecode::Operations as _;

impl FunctionCompiler<'_, '_> {
    pub(super) fn static_member(&mut self, value: &StaticMemberExpression<'_>) -> Register {
        if value.optional {
            self.optional_static_get(&value.object, value.property.name.as_str())
        } else if matches!(&value.object, Expression::Super(_)) {
            let base = self.expression(&value.object);
            let key = self.literal(Constant::String(value.property.name.as_str().into()));
            let receiver = self.reg();
            self.emit(
                Op::LoadThis,
                receiver,
                Register::from_raw(0),
                Register::from_raw(0),
                0,
            );
            self.super_get(base, key, receiver)
        } else {
            self.static_get(&value.object, value.property.name.as_str())
        }
    }

    pub(super) fn computed_member(&mut self, value: &ComputedMemberExpression<'_>) -> Register {
        if value.optional {
            self.optional_computed_get(&value.object, &value.expression)
        } else if matches!(&value.object, Expression::Super(_)) {
            let receiver = self.reg();
            self.emit(
                Op::LoadThis,
                receiver,
                Register::from_raw(0),
                Register::from_raw(0),
                0,
            );
            let key = self.expression(&value.expression);
            let base = self.expression(&value.object);
            self.super_get(base, key, receiver)
        } else {
            self.computed_get(&value.object, &value.expression)
        }
    }

    pub(super) fn optional_static_get(&mut self, object: &Expression<'_>, key: &str) -> Register {
        let base = self.expression(object);
        let (dst, end, jump_property) = self.emit_optional_prefix(base);
        let atom = self.owner.atom(key);
        let cache = self.owner.cache_site();
        self.patch_instruction(jump_property, self.code.len() as u32);
        self.get_field(dst, base, cache, atom);
        if let Some(end) = end {
            self.patch(end);
        }
        dst
    }

    pub(super) fn optional_computed_get(
        &mut self,
        object: &Expression<'_>,
        key: &Expression<'_>,
    ) -> Register {
        let base = self.expression(object);
        let (dst, end, jump_property) = self.emit_optional_prefix(base);
        self.patch_instruction(jump_property, self.code.len() as u32);
        let key = self.expression_outside_optional_chain(key);
        self.emit(Op::GetIndex, dst, base, key, 0);
        if let Some(end) = end {
            self.patch(end);
        }
        dst
    }

    pub(super) fn expression_outside_optional_chain(
        &mut self,
        expression: &Expression<'_>,
    ) -> Register {
        let chain = self.pending.optional_chain_end_edges.take();
        let value = self.expression(expression);
        self.pending.optional_chain_end_edges = chain;
        value
    }

    /// One fused test of `value` against `constant` by strict identity (`JumpBinaryFalse`,
    /// which the lane runs as `lane_jump_nullish_false` for `null` and `undefined`): the jump
    /// is taken when they are identical (`when_identical`), else when they differ.
    pub(in crate::compile) fn jump_strictly(
        &mut self,
        value: Register,
        constant: Constant,
        when_identical: bool,
    ) -> usize {
        let operator = if when_identical {
            BinaryOperator::StrictInequality
        } else {
            BinaryOperator::StrictEquality
        };
        let constant = self.constant_operand(constant);
        self.emit(
            Op::JumpBinaryFalse,
            Register::from_raw(operator as u16),
            Register::from_raw(Operand::register(value).0),
            Register::from_raw(constant.0),
            0,
        )
    }

    pub(super) fn emit_optional_prefix(
        &mut self,
        value: Register,
    ) -> (Register, Option<usize>, usize) {
        let dst = self.reg();
        let jump_null = self.jump_strictly(value, Constant::Null, true);
        let jump_not_undefined = self.jump_strictly(value, Constant::Undefined, false);
        self.patch(jump_null);
        let undefined = self.literal(Constant::Undefined);
        self.emit(Op::Move, dst, undefined, Register::from_raw(0), 0);
        let end = self.emit(
            Op::Jump,
            Register::from_raw(0),
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        let end = if let Some(edges) = &mut self.pending.optional_chain_end_edges {
            edges.push(end);
            None
        } else {
            Some(end)
        };
        (dst, end, jump_not_undefined)
    }

    pub(super) fn chain_expression(&mut self, value: &ChainElement<'_>) -> Register {
        let parent_chain = self.pending.optional_chain_end_edges.take();
        let result = self.reg();
        let undefined = self.literal(Constant::Undefined);
        self.emit(Op::Move, result, undefined, Register::from_raw(0), 0);
        self.pending.optional_chain_end_edges = Some(Vec::new());
        let value = self.chain_element_expression(value);
        self.emit(Op::Move, result, value, Register::from_raw(0), 0);
        self.close_optional_chain(parent_chain);
        result
    }

    pub(super) fn chain_callee(&mut self, value: &ChainElement<'_>) -> (Register, Register) {
        let parent_chain = self.pending.optional_chain_end_edges.take();
        let callee = self.literal(Constant::Undefined);
        let receiver = self.literal(Constant::Undefined);
        self.pending.optional_chain_end_edges = Some(Vec::new());
        let (value, this) = match value {
            ChainElement::StaticMemberExpression(member) => self.static_member_callee(member),
            ChainElement::ComputedMemberExpression(member) => self.computed_member_callee(member),
            ChainElement::PrivateFieldExpression(member) => self.private_field_callee(member),
            _ => {
                let value = self.chain_element_expression(value);
                let this = self.literal(Constant::Undefined);
                (value, this)
            }
        };
        self.emit(Op::Move, callee, value, Register::from_raw(0), 0);
        self.emit(Op::Move, receiver, this, Register::from_raw(0), 0);
        self.close_optional_chain(parent_chain);
        (callee, receiver)
    }

    /// Patches the pending short-circuit edges of the chain just compiled to here, and restores
    /// the enclosing chain's edges.
    fn close_optional_chain(&mut self, parent_chain: Option<Vec<usize>>) {
        let end = self.code.len() as u32;
        for edge in self
            .pending
            .optional_chain_end_edges
            .take()
            .unwrap_or_default()
        {
            self.patch_instruction(edge, end);
        }
        self.pending.optional_chain_end_edges = parent_chain;
    }

    fn chain_element_expression(&mut self, value: &ChainElement<'_>) -> Register {
        let offset = match value {
            ChainElement::StaticMemberExpression(member) => {
                self.static_access_source_offset(member)
            }
            ChainElement::ComputedMemberExpression(member) => {
                self.computed_access_source_offset(member)
            }
            ChainElement::PrivateFieldExpression(member) => member.field.span.start,
            _ => return self.chain_element_at_current_position(value),
        };
        self.with_source_offset(offset, |compiler| {
            compiler.chain_element_at_current_position(value)
        })
    }

    fn chain_element_at_current_position(&mut self, value: &ChainElement<'_>) -> Register {
        match value {
            ChainElement::CallExpression(item) => self.optional_call(item),
            ChainElement::TSNonNullExpression(item) => self.expression(&item.expression),
            ChainElement::StaticMemberExpression(item) => {
                if item.optional {
                    self.optional_static_get(&item.object, item.property.name.as_str())
                } else {
                    self.static_get(&item.object, item.property.name.as_str())
                }
            }
            ChainElement::ComputedMemberExpression(item) => {
                if item.optional {
                    self.optional_computed_get(&item.object, &item.expression)
                } else {
                    self.computed_get(&item.object, &item.expression)
                }
            }
            ChainElement::PrivateFieldExpression(item) => self.private_field_callee(item).0,
        }
    }

    pub(super) fn delete_chain(&mut self, value: &ChainElement<'_>) -> Register {
        let parent_chain = self.pending.optional_chain_end_edges.take();
        let result = self.literal(Constant::Boolean(true));
        self.pending.optional_chain_end_edges = Some(Vec::new());
        let reference = match value {
            ChainElement::StaticMemberExpression(member) => {
                let receiver = self.expression(&member.object);
                if member.optional {
                    let (_, _, jump) = self.emit_optional_prefix(receiver);
                    self.patch_instruction(jump, self.code.len() as u32);
                }
                let key = self.literal(Constant::String(member.property.name.as_str().into()));
                Some((receiver, key))
            }
            ChainElement::ComputedMemberExpression(member) => {
                let receiver = self.expression(&member.object);
                if member.optional {
                    let (_, _, jump) = self.emit_optional_prefix(receiver);
                    self.patch_instruction(jump, self.code.len() as u32);
                }
                let key = self.expression_outside_optional_chain(&member.expression);
                Some((receiver, key))
            }
            _ => {
                self.chain_element_expression(value);
                None
            }
        };
        if let Some((receiver, key)) = reference {
            let delete = self.strict_form(Op::Delete, Op::DeleteStrict);
            self.emit(delete, result, receiver, key, 0);
        }
        self.close_optional_chain(parent_chain);
        result
    }

    pub(super) fn optional_call(&mut self, value: &CallExpression<'_>) -> Register {
        let previous = self
            .current_source_position
            .replace(self.owner.source_offset(self.call_source_offset(value)));
        let result = self.optional_call_at_current_position(value);
        self.current_source_position = previous;
        result
    }

    fn optional_call_at_current_position(&mut self, value: &CallExpression<'_>) -> Register {
        if matches!(&value.callee, Expression::Super(_)) {
            return self.call(value);
        }
        let (callee, this) = self.callee(&value.callee);
        let (dst, end) = if value.optional {
            let (dst, end, jump_call) = self.emit_optional_prefix(callee);
            self.patch_instruction(jump_call, self.code.len() as u32);
            (dst, end)
        } else {
            (self.reg(), None)
        };
        if Self::has_spread(&value.arguments) {
            let chain = self.pending.optional_chain_end_edges.take();
            let result = self.spread_call(callee, this, &value.arguments);
            self.pending.optional_chain_end_edges = chain;
            self.emit(Op::Move, dst, result, Register::from_raw(0), 0);
            if let Some(end) = end {
                self.patch(end);
            }
            return dst;
        }
        let chain = self.pending.optional_chain_end_edges.take();
        let (base, count) = self.arguments(&value.arguments);
        self.pending.optional_chain_end_edges = chain;
        self.emit(
            Op::Call,
            dst,
            callee,
            this,
            crate::bytecode::ImmediateLayout::call_immediate(base, count, false, false),
        );
        if let Some(end) = end {
            self.patch(end);
        }
        dst
    }
}
