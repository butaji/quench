//! Statement compilation: return and exits.

use super::*;

impl FunctionCompiler<'_, '_> {
    pub(super) fn with_statement(&mut self, item: &WithStatement<'_>) {
        self.clear_statement_completion();
        let object = self.expression(&item.object);
        let enter = self.load_name(crate::bytecode::WITH_ENTER_BINDING);
        let argument = self.reg();
        self.emit(Op::Move, argument, object, Register::from_raw(0), 0);
        let ignored = self.reg();
        self.emit(
            Op::Call,
            ignored,
            enter,
            enter,
            crate::bytecode::ImmediateLayout::call_immediate(argument, 1, false, false),
        );
        self.with_depth = self.with_depth.saturating_add(1);
        self.statement(&item.body);
        self.with_depth = self.with_depth.saturating_sub(1);
        self.emit_with_exit();
    }

    pub(super) fn emit_with_exit(&mut self) {
        let exit = self.load_name(crate::bytecode::WITH_EXIT_BINDING);
        let ignored = self.reg();
        self.emit(Op::Call, ignored, exit, exit, 0);
    }

    pub(super) fn emit_with_exits_to(&mut self, target_depth: u16) {
        let exits = self.with_depth.saturating_sub(target_depth);
        for _ in 0..exits {
            self.emit_with_exit();
        }
    }

    pub(super) fn return_statement(&mut self, item: &ReturnStatement<'_>) {
        if let Some(value) = &item.argument {
            self.return_expression(value);
        } else {
            let value = self.literal(Constant::Undefined);
            self.emit_return(value);
        }
    }

    pub(super) fn close_active_iterators(&mut self, target_depth: usize) {
        if self.iterations.closures.len() <= target_depth {
            return;
        }
        let start = self.code.len() as u32;
        let close_fn = self.load_name(crate::bytecode::ITERATOR_CLOSE_BINDING);
        let iterators = self.iterations.closures[target_depth..].to_vec();
        for closure in iterators.into_iter().rev() {
            let iterator = self.load_atom(closure.iterator);
            let ignored = self.reg();
            self.emit(Op::Call, ignored, close_fn, iterator, 0);
            if closure.asynchronous {
                let awaited = self.reg();
                self.emit(Op::Await, awaited, ignored, Register::from_raw(0), 0);
            }
        }
        self.record_iterator_close_exclusion(start);
    }

    pub(in crate::compile::ast) fn close_iterators_leaving(
        &mut self,
        control_index: usize,
        iterator_depth: usize,
    ) {
        let closures = self
            .iterations
            .closures
            .iter()
            .skip(iterator_depth)
            .rev()
            .copied()
            .filter(|closure| closure.control_depth > control_index)
            .collect::<Vec<_>>();
        if closures.is_empty() {
            return;
        }
        let start = self.code.len() as u32;
        let close_fn = self.load_name(crate::bytecode::ITERATOR_CLOSE_BINDING);
        for closure in closures {
            let iterator = self.load_atom(closure.iterator);
            let ignored = self.reg();
            self.emit(Op::Call, ignored, close_fn, iterator, 0);
            if closure.asynchronous {
                let awaited = self.reg();
                self.emit(Op::Await, awaited, ignored, Register::from_raw(0), 0);
            }
        }
        self.record_iterator_close_exclusion(start);
    }

    pub(super) fn record_iterator_close_exclusion(&mut self, start: u32) {
        let end = self.code.len() as u32;
        self.iterations.close_ranges.push((start, end));
        if let Some(ranges) = self.iterations.close_exclusions.last_mut() {
            ranges.push((start, end));
        }
    }

    pub(super) fn return_expression(&mut self, expression: &Expression<'_>) {
        if !self.pending.finally_contexts.is_empty() {
            let value = self.expression(expression);
            self.emit_return_value(value);
            return;
        }
        match expression {
            // Fuse a terminal read only. In a larger expression both projections
            // must remain visible to the ordinary field and guard rows.
            Expression::StaticMemberExpression(outer)
                if !outer.optional
                    && let Expression::StaticMemberExpression(inner) = &outer.object
                    && !inner.optional
                    && matches!(&inner.object, Expression::ThisExpression(_))
                    && self.this_override.is_none() =>
            {
                let offset = self.owner.source_offset(self.static_access_source_offset(outer));
                let previous = self.current_source_position.replace(offset);
                let value = self.this_nested_field_get(inner, outer.property.name.as_str());
                self.current_source_position = previous;
                self.emit_return_value(value);
            }
            Expression::LogicalExpression(_) if <Self as crate::bytecode::ConditionCompiler<_>>::boolean_test(expression) => {
                let value = self.boolean_register(expression);
                self.emit_return_value(value);
            }
            Expression::LogicalExpression(value) => self.return_logical(value),
            Expression::ConditionalExpression(value) => {
                let alternate = self.condition(&value.test);
                self.return_expression(&value.consequent);
                self.patch_exits(&alternate);
                self.return_expression(&value.alternate);
            }
            _ => {
                let value = self.expression(expression);
                self.emit_return_value(value);
            }
        }
    }

    pub(in crate::compile::ast) fn emit_return(&mut self, value: Register) {
        let iterator_depth = self
            .pending
            .finally_contexts
            .last()
            .map_or(0, |context| context.iterator_depth);
        self.close_active_iterators(iterator_depth);
        let Some(context) = self.pending.finally_contexts.last() else {
            self.emit(
                Op::Return,
                value,
                Register::from_raw(0),
                Register::from_raw(0),
                0,
            );
            return;
        };
        let return_atom = context.return_atom;
        self.store_atom(return_atom, value);
        let edge = self.emit(
            Op::Jump,
            Register::from_raw(0),
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        self.pending
            .finally_contexts
            .last_mut()
            .expect("finally context remains active")
            .return_edges
            .push(edge);
    }

    pub(super) fn emit_return_value(&mut self, value: Register) {
        let value = if self.kind.is_async() && self.kind.is_generator() {
            let awaited = self.reg();
            self.emit(Op::Await, awaited, value, Register::from_raw(0), 0);
            awaited
        } else {
            value
        };
        self.emit_return(value);
    }

    pub(super) fn return_logical(&mut self, value: &LogicalExpression<'_>) {
        if !value.operator.is_coalesce()
            && <Self as crate::bytecode::ConditionCompiler<_>>::boolean_test(&value.left)
        {
            // The left's short-circuit returns its Boolean; the fall-through returns the right.
            let short = value.operator.is_or();
            let exits = self.condition_exits(&value.left, short);
            self.return_expression(&value.right);
            self.patch_exits(&exits);
            let result = self.reg();
            self.load_boolean(result, short);
            self.emit_return(result);
            return;
        }
        let left = self.expression(&value.left);
        if value.operator.is_coalesce() {
            let check_undefined = self.jump_strictly(left, Constant::Null, false);
            self.return_expression(&value.right);
            self.patch(check_undefined);
            let return_left = self.jump_strictly(left, Constant::Undefined, false);
            self.return_expression(&value.right);
            self.patch(return_left);
            self.emit_return(left);
            return;
        }
        let false_edge = self.emit(
            Op::JumpFalse,
            left,
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        if value.operator.is_or() {
            self.emit_return(left);
            self.patch(false_edge);
            self.return_expression(&value.right);
        } else {
            self.return_expression(&value.right);
            self.patch(false_edge);
            self.emit_return(left);
        }
    }
}
