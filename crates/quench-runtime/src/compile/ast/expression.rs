use super::destructure::AssignmentReference;
use super::static_constants::StaticKey;
use super::*;

pub(super) use crate::bytecode::ConditionExits;

/// The TypeError message for assigning an immutable binding, as V8 words it.
const ASSIGNMENT_TO_CONSTANT: &str = "Assignment to constant variable.";
use crate::compile::early::ARGUMENTS;
use crate::property_names::LENGTH;

mod atom_loads;
mod atom_stores;
mod conditional_exits;
mod function_expressions;
mod property_access;
mod regexp_literals;
impl FunctionCompiler<'_, '_> {
    pub(crate) fn expression(&mut self, expression: &Expression<'_>) -> Register {
        self.expression_with_debug_name(expression, None)
    }

    pub(crate) fn expression_with_debug_name(
        &mut self,
        expression: &Expression<'_>,
        debug_name: Option<Atom>,
    ) -> Register {
        let start = match expression {
            Expression::CallExpression(call) => self.call_source_offset(call),
            Expression::StaticMemberExpression(member) => self.static_access_source_offset(member),
            Expression::ComputedMemberExpression(member) => {
                self.computed_access_source_offset(member)
            }
            Expression::PrivateFieldExpression(member) => member.field.span.start,
            _ => expression.span().start,
        };
        let previous = self
            .current_source_position
            .replace(self.owner.source_offset(start));
        let start = self.regs.next_reg;
        let result = self.expression_at_current_position(expression, debug_name);
        self.current_source_position = previous;
        // An expression hands its consumer one register: every temporary it allocated
        // besides its result is dead once it completes, and the next one reuses them.
        self.regs.next_reg = if result >= start {
            result.offset(1)
        } else {
            start
        };
        result
    }

    /// Compiles `expression` so that its value ends in `dst`, which the caller reads in place of
    /// the register it would otherwise get. `dst` is a register the caller allocated before the
    /// call, so the expression's temporaries sit above it.
    pub(in crate::compile) fn expression_into(
        &mut self,
        expression: &Expression<'_>,
        dst: Register,
    ) {
        self.expression_into_named(expression, None, dst);
    }

    /// `expression_into` for an expression that may name a function (`debug_name`).
    pub(in crate::compile) fn expression_into_named(
        &mut self,
        expression: &Expression<'_>,
        debug_name: Option<Atom>,
        dst: Register,
    ) {
        let first_pc = self.code.len();
        let start = self.regs.next_reg;
        let value = self.expression_with_debug_name(expression, debug_name);
        if value == dst {
            return;
        }
        if value >= start && self.retarget_final_result(first_pc, value, dst) {
            return;
        }
        self.emit(Op::Move, dst, value, Register::from_raw(0), 0);
    }

    /// Makes the last instruction emitted since `first_pc` write `dst` instead of `value`, when
    /// that instruction is the expression's own producer of `value`: a plain producer whose
    /// result is `value` and not read by it (`plain_producer`). Nothing in between may jump, since
    /// a jump that passes the producer would leave `value` unwritten on its path, and a jump
    /// emitted but not yet patched is not visible here, so any jump keeps the copy. Returns
    /// whether it retargeted.
    fn retarget_final_result(&mut self, first_pc: usize, value: Register, dst: Register) -> bool {
        let Some(last) = self.code.len().checked_sub(1).filter(|&pc| pc >= first_pc) else {
            return false;
        };
        if self.jumps_between(first_pc, last) {
            return false;
        }
        let instruction = self.code[last];
        if dst.raw() > crate::bytecode::REGISTER_MASK {
            return false;
        }
        if instruction.is_wide() {
            self.retarget_wide_result(instruction.wide_index(), value, dst)
        } else {
            self.retarget_narrow_result(last, value, dst)
        }
    }

    /// Whether an instruction of `code[first_pc..last]` is a jump.
    fn jumps_between(&self, first_pc: usize, last: usize) -> bool {
        let jumps = |op: Op| {
            matches!(
                op.control_flow_layout(),
                crate::bytecode::ControlFlowLayout::Jump
                    | crate::bytecode::ControlFlowLayout::ConditionalJump
                    | crate::bytecode::ControlFlowLayout::BranchTable
            )
        };
        self.code[first_pc..last].iter().any(|&instruction| {
            let op = crate::bytecode::widen(instruction, &self.wide).op();
            jumps(op)
        })
    }

    fn retarget_wide_result(&mut self, index: usize, value: Register, dst: Register) -> bool {
        let wide = self.wide[index];
        if !crate::compile::rewrite::plain_producer(wide.op())
            || Register::from_raw(wide.a()) != value
        {
            return false;
        }
        self.wide[index].set_a(dst.raw());
        true
    }

    fn retarget_narrow_result(&mut self, last: usize, value: Register, dst: Register) -> bool {
        let instruction = self.code[last];
        if !crate::compile::rewrite::plain_producer(instruction.op())
            || instruction.result_register() != value
            || instruction.result_flags() != 0
        {
            return false;
        }
        let mut retargeted = instruction;
        retargeted.set_result_register(dst);
        self.code[last] = retargeted;
        true
    }

    fn expression_at_current_position(
        &mut self,
        expression: &Expression<'_>,
        debug_name: Option<Atom>,
    ) -> Register {
        // Only a direct read or update of a local consumes the last-operand mark; every
        // nested operand starts unmarked.
        let last_operand = std::mem::take(&mut self.last_operand);
        match expression {
            Expression::TSAsExpression(value) => {
                self.expression_with_debug_name(&value.expression, debug_name)
            }
            Expression::TSSatisfiesExpression(value) => {
                self.expression_with_debug_name(&value.expression, debug_name)
            }
            Expression::TSTypeAssertion(value) => {
                self.expression_with_debug_name(&value.expression, debug_name)
            }
            Expression::TSNonNullExpression(value) => {
                self.expression_with_debug_name(&value.expression, debug_name)
            }
            Expression::TSInstantiationExpression(value) => {
                self.expression_with_debug_name(&value.expression, debug_name)
            }
            Expression::Identifier(value) => {
                self.last_operand = last_operand;
                self.read_identifier(value)
            }
            Expression::UpdateExpression(value) => {
                self.last_operand = last_operand;
                self.update(value, true)
            }
            _ => self.literal_expression(expression, debug_name),
        }
    }

    /// A literal's value, a template or a tagged template.
    fn literal_expression(
        &mut self,
        expression: &Expression<'_>,
        debug_name: Option<Atom>,
    ) -> Register {
        match expression {
            Expression::NumericLiteral(value) => self.literal(Constant::Number(value.value)),
            Expression::StringLiteral(value) => self.string_literal(value),
            Expression::BigIntLiteral(value) => self.bigint_literal(value),
            Expression::RegExpLiteral(value) => self.regexp_literal(value, false),
            Expression::TemplateLiteral(value) => self.template_literal(value),
            Expression::TaggedTemplateExpression(value) => self.tagged_template(value),
            Expression::BooleanLiteral(value) => self.literal(Constant::Boolean(value.value)),
            Expression::NullLiteral(_) => self.literal(Constant::Null),
            _ => self.name_expression(expression, debug_name),
        }
    }

    /// The bindings and functions an expression names: `this`, `new.target`, `import.meta`, `super` and closures.
    fn name_expression(
        &mut self,
        expression: &Expression<'_>,
        debug_name: Option<Atom>,
    ) -> Register {
        match expression {
            Expression::ThisExpression(_) => self.load_this_value(),
            Expression::NewTarget(_) => self.load_name(crate::bytecode::NEW_TARGET_BINDING),
            Expression::ImportMeta(_) => self.import_meta(expression),
            Expression::Super(_) => self.super_base(),
            Expression::FunctionExpression(value) => {
                self.named_function_expression(value, debug_name)
            }
            Expression::ArrowFunctionExpression(value) => {
                self.named_arrow_expression(value, debug_name)
            }
            Expression::ClassExpression(value) => self.class_expression(value),
            _ => self.member_expression(expression, debug_name),
        }
    }

    /// The object and array literals and the property reads and writes.
    fn member_expression(
        &mut self,
        expression: &Expression<'_>,
        debug_name: Option<Atom>,
    ) -> Register {
        match expression {
            Expression::ArrayExpression(_) | Expression::ObjectExpression(_)
                if let Some(literal) = self.literal_template(expression) =>
            {
                literal
            }
            Expression::ArrayExpression(value) => self.array_expression(value),
            Expression::ObjectExpression(value) => self.object_expression(value),
            Expression::StaticMemberExpression(value) => self.static_member(value),
            Expression::PrivateFieldExpression(value) => {
                let name = self.owner.private_name_text(value.field.span);
                self.static_get(&value.object, &name)
            }
            Expression::ComputedMemberExpression(value) => self.computed_member(value),
            Expression::ChainExpression(value) => self.chain_expression(&value.expression),
            Expression::AssignmentExpression(value) => self.assignment(value),
            _ => self.operator_expression(expression, debug_name),
        }
    }

    /// The operators, calls and constructions.
    fn operator_expression(
        &mut self,
        expression: &Expression<'_>,
        debug_name: Option<Atom>,
    ) -> Register {
        match expression {
            Expression::BinaryExpression(value) => self.binary(value),
            Expression::PrivateInExpression(value) => {
                let atom = self.owner.private_name_atom(value.left.span);
                let object = self.expression(&value.right);
                let result = self.reg();
                self.emit(Op::PrivateIn, result, object, Register::from_raw(0), atom.raw());
                result
            }
            Expression::UnaryExpression(value) => self.unary(value),
            Expression::LogicalExpression(value) => self.logical(value, debug_name),
            Expression::ConditionalExpression(value) => self.conditional(value, debug_name),
            Expression::CallExpression(value) if value.optional => self.optional_call(value),
            Expression::CallExpression(value) => self.call(value),
            Expression::NewExpression(value) => self.construct(value),
            _ => self.control_expression(expression, debug_name),
        }
    }

    /// The sequences, the parenthesized and dynamic `import()` forms, and the suspensions (`await`, `yield`).
    fn control_expression(
        &mut self,
        expression: &Expression<'_>,
        debug_name: Option<Atom>,
    ) -> Register {
        match expression {
            Expression::SequenceExpression(value) => self.sequence_expression(value, debug_name),
            Expression::ParenthesizedExpression(value) => {
                // `(function () {})` is the conventional mark of a function about to run, as
                // a bundle's module functions and a UMD factory are.
                self.owner.note_invoked_callee(&value.expression);
                self.expression_with_debug_name(&value.expression, debug_name)
            }
            Expression::ImportExpression(value) => self.dynamic_import(value),
            Expression::AwaitExpression(value) if self.kind.is_async() => {
                let source = self.expression(&value.argument);
                let destination = self.reg();
                self.emit(Op::Await, destination, source, Register::from_raw(0), 0);
                destination
            }
            Expression::YieldExpression(value) if self.kind.is_generator() && value.delegate => {
                self.delegated_yield(value)
            }
            Expression::YieldExpression(value) if self.kind.is_generator() => {
                self.yield_value(value)
            }
            _ => {
                self.owner.reject(
                    expression.span(),
                    "expression is outside the supported subset",
                );
                self.literal(Constant::Undefined)
            }
        }
    }

    /// A read of an identifier, which is the `arguments` binding where the arguments alias names it.
    fn read_identifier(&mut self, value: &oxc_ast::ast::IdentifierReference<'_>) -> Register {
        let name = value.name.as_str();
        self.load_name(if self.modes.arguments_alias.as_deref() == Some(name) {
            ARGUMENTS
        } else {
            name
        })
    }

    fn import_meta(&mut self, expression: &Expression<'_>) -> Register {
        if !self.owner.script.module_goal {
            self.owner.reject(
                expression.span(),
                "SyntaxError: import.meta is only valid in modules",
            );
        }
        let result = self.reg();
        self.emit(
            Op::LoadImportMeta,
            result,
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        result
    }

    /// A function expression, named by `debug_name` where it is anonymous.
    fn named_function_expression(
        &mut self,
        value: &oxc_ast::ast::Function<'_>,
        debug_name: Option<Atom>,
    ) -> Register {
        let function = self.function_expression(value);
        if value.id.is_none()
            && let Some(name) = debug_name
        {
            self.emit(
                Op::SetFunctionDebugName,
                function,
                Register::from_raw(0),
                Register::from_raw(0),
                name.raw(),
            );
        }
        function
    }

    /// An arrow function, named by `debug_name`.
    fn named_arrow_expression(
        &mut self,
        value: &oxc_ast::ast::ArrowFunctionExpression<'_>,
        debug_name: Option<Atom>,
    ) -> Register {
        let function = self.arrow_function_expression(value);
        if let Some(name) = debug_name {
            self.emit(
                Op::SetFunctionDebugName,
                function,
                Register::from_raw(0),
                Register::from_raw(0),
                name.raw(),
            );
        }
        function
    }

    /// `import(specifier, options)`: a call of the host's dynamic-import hook with the phase.
    fn dynamic_import(&mut self, value: &oxc_ast::ast::ImportExpression<'_>) -> Register {
        let specifier = self.expression(&value.source);
        let options = if let Some(options) = value.options.as_ref() {
            self.expression(options)
        } else {
            self.literal(Constant::Undefined)
        };
        let phase = match value.phase {
            Some(oxc_ast::ast::ImportPhase::Source) => crate::bytecode::ModuleRequestPhase::Source,
            Some(oxc_ast::ast::ImportPhase::Defer) => crate::bytecode::ModuleRequestPhase::Defer,
            None => crate::bytecode::ModuleRequestPhase::Evaluation,
        };
        let phase = self.literal(Constant::Number(phase.runtime_value()));
        let callee = self.load_name("\0quench:dynamic-import");
        let this = self.literal(Constant::Undefined);
        let base = self.regs.next_reg;
        let arguments = [specifier, options, phase];
        let count = arguments.len() as u16;
        for argument in arguments {
            let slot = self.reg();
            self.emit(Op::Move, slot, argument, Register::from_raw(0), 0);
        }
        let result = self.reg();
        self.emit(
            Op::Call,
            result,
            callee,
            this,
            crate::bytecode::ImmediateLayout::call_immediate(base, count, false, false),
        );
        result
    }

    /// `yield* iterable`: its iterator and result registers start undefined for the `YieldStar` step to fill.
    fn delegated_yield(&mut self, value: &oxc_ast::ast::YieldExpression<'_>) -> Register {
        let source = if let Some(argument) = value.argument.as_ref() {
            self.expression(argument)
        } else {
            self.literal(Constant::Undefined)
        };
        let destination = self.reg();
        let undefined = self.literal(Constant::Undefined);
        self.emit(Op::Move, destination, undefined, Register::from_raw(0), 0);
        let iterator = self.reg();
        self.emit(Op::Move, iterator, undefined, Register::from_raw(0), 0);
        let awaited_result = self.reg();
        self.emit(
            Op::Move,
            awaited_result,
            undefined,
            Register::from_raw(0),
            0,
        );
        let next_method = self.reg();
        self.emit(Op::Move, next_method, undefined, Register::from_raw(0), 0);
        let state =
            crate::bytecode::ImmediateLayout::register_pair_immediate(awaited_result, next_method);
        self.emit(Op::YieldStar, destination, source, iterator, state);
        destination
    }

    fn yield_value(&mut self, value: &oxc_ast::ast::YieldExpression<'_>) -> Register {
        let source = if let Some(argument) = value.argument.as_ref() {
            self.expression(argument)
        } else {
            self.literal(Constant::Undefined)
        };
        let destination = self.reg();
        self.emit(Op::Yield, destination, source, Register::from_raw(0), 0);
        destination
    }
}

/// Whether a test of `operator`'s result is one compare-and-jump (`JumpBinaryFalse`): the
/// relations, the equalities, `in` and `instanceof`, whose result is a boolean.
fn fuses_with_jump(operator: oxc_ast::ast::BinaryOperator) -> bool {
    use oxc_ast::ast::BinaryOperator as B;
    matches!(
        operator,
        B::LessThan
            | B::LessEqualThan
            | B::GreaterThan
            | B::GreaterEqualThan
            | B::Equality
            | B::Inequality
            | B::StrictEquality
            | B::StrictInequality
            | B::In
            | B::Instanceof
    )
}

/// `fuses_with_jump` of an operator's bytecode number.
pub(crate) fn fuses_with_jump_operator(operator: u32) -> bool {
    use oxc_ast::ast::BinaryOperator as B;
    [
        B::LessThan,
        B::LessEqualThan,
        B::GreaterThan,
        B::GreaterEqualThan,
        B::Equality,
        B::Inequality,
        B::StrictEquality,
        B::StrictInequality,
        B::In,
        B::Instanceof,
    ]
    .into_iter()
    .any(|candidate| candidate as u32 == operator)
}

/// A comparison of a constant with a register, `C < r`, as the mirrored comparison of the
/// register with the constant, `r > C`: the forms the lane specializes take the constant on the
/// right. A constant is a primitive, so neither order has an effect to keep, and each relation
/// holds of its mirror exactly (NaN makes both false). Any other operation stays as it is.
fn constant_right(op: u32, left: Operand, right: Operand) -> (u32, Operand, Operand) {
    use crate::bytecode::OperandKind;
    use oxc_ast::ast::BinaryOperator as B;
    if left.kind() != Some(OperandKind::Constant) || right.kind() != Some(OperandKind::Register) {
        return (op, left, right);
    }
    let mirrored = [
        (B::LessThan, B::GreaterThan),
        (B::GreaterThan, B::LessThan),
        (B::LessEqualThan, B::GreaterEqualThan),
        (B::GreaterEqualThan, B::LessEqualThan),
        (B::Equality, B::Equality),
        (B::Inequality, B::Inequality),
        (B::StrictEquality, B::StrictEquality),
        (B::StrictInequality, B::StrictInequality),
    ]
    .into_iter()
    .find(|(operator, _)| *operator as u32 == op);
    match mirrored {
        Some((_, mirror)) => (mirror as u32, right, left),
        None => (op, left, right),
    }
}
