use super::*;

mod assignment_patterns;
mod assignment_references;
mod binding_iterators;
mod binding_patterns;

#[derive(Clone, Copy)]
struct BindingIterator {
    iterator: Register,
    next: Register,
    done: Register,
}

/// What a destructuring property reads (`FunctionCompiler::pattern_key`).
#[derive(Clone, Copy)]
enum PatternKey {
    /// A `GetIndex` of a key register: a property key or an array index.
    Index(Register),
    /// A `GetField` of a static name.
    Named(Atom),
}

#[derive(Clone, Copy)]
pub(super) enum AssignmentReference {
    Abrupt(Register),
    Name {
        atom: Atom,
        environment: Option<Register>,
    },
    ThisField(Atom),
    Field {
        object: Register,
        atom: Atom,
    },
    SuperField {
        base: Register,
        key: Register,
        receiver: Register,
    },
    PrivateField {
        object: Register,
        atom: Atom,
    },
    Index {
        object: Register,
        key: Register,
    },
    SuperIndex {
        base: Register,
        key: Register,
        receiver: Register,
    },
}

/// The `AssignmentOperator` discriminants of the logical assignments, as `u8` operator codes.
const LOGICAL_OR_ASSIGN: u8 = AssignmentOperator::LogicalOr as u8;
const LOGICAL_AND_ASSIGN: u8 = AssignmentOperator::LogicalAnd as u8;
const LOGICAL_NULLISH_ASSIGN: u8 = AssignmentOperator::LogicalNullish as u8;
/// The distance from a compound assignment's operator code to the binary operator code it applies.
const COMPOUND_TO_BINARY_OFFSET: u8 = 7;
/// The rejection for a destructuring key the compiler does not lower.
const DESTRUCTURING_KEY_UNSUPPORTED: &str = "destructuring key is unsupported";
/// The rejection for an assignment target the compiler does not lower.
const ASSIGNMENT_TARGET_UNSUPPORTED: &str = "assignment target unsupported";

impl FunctionCompiler<'_, '_> {
    /// The jump that skips the right side of the logical assignment `operator` (`||=`, `&&=`,
    /// `??=`) when `old` settles it; the caller patches it to the store's end.
    fn logical_assignment_skip(&mut self, operator: u8, old: Register) -> usize {
        match operator {
            LOGICAL_OR_ASSIGN => {
                let evaluate_right = self.emit(
                    Op::JumpFalse,
                    old,
                    Register::from_raw(0),
                    Register::from_raw(0),
                    0,
                );
                let skip = self.emit(
                    Op::Jump,
                    Register::from_raw(0),
                    Register::from_raw(0),
                    Register::from_raw(0),
                    0,
                );
                self.patch(evaluate_right);
                skip
            }
            LOGICAL_AND_ASSIGN => self.emit(
                Op::JumpFalse,
                old,
                Register::from_raw(0),
                Register::from_raw(0),
                0,
            ),
            LOGICAL_NULLISH_ASSIGN => {
                let null = self.literal(Constant::Null);
                let is_null = self.emit_binary(
                    BinaryOperator::StrictEquality as u32,
                    Operand::register(old),
                    Operand::register(null),
                );
                let not_null = self.emit(
                    Op::JumpFalse,
                    is_null,
                    Register::from_raw(0),
                    Register::from_raw(0),
                    0,
                );
                let evaluate_null = self.emit(
                    Op::Jump,
                    Register::from_raw(0),
                    Register::from_raw(0),
                    Register::from_raw(0),
                    0,
                );
                self.patch(not_null);
                let undefined = self.literal(Constant::Undefined);
                let is_undefined = self.emit_binary(
                    BinaryOperator::StrictEquality as u32,
                    Operand::register(old),
                    Operand::register(undefined),
                );
                let skip = self.emit(
                    Op::JumpFalse,
                    is_undefined,
                    Register::from_raw(0),
                    Register::from_raw(0),
                    0,
                );
                self.patch(evaluate_null);
                skip
            }
            _ => unreachable!(),
        }
    }

    pub(super) fn assignment(&mut self, value: &AssignmentExpression<'_>) -> Register {
        if let Some(target) = value.left.as_simple_assignment_target() {
            self.simple_assignment(value, target)
        } else if value.operator == AssignmentOperator::Assign {
            let right = self.expression(&value.right);
            self.assign_pattern(&value.left, right);
            right
        } else {
            let right = self.expression(&value.right);
            self.owner
                .reject(value.span, "compound assignment pattern unsupported");
            right
        }
    }

    /// Compiles an assignment whose left side is a name or a member: a plain, a logical or a compound one.
    fn simple_assignment(
        &mut self,
        value: &AssignmentExpression<'_>,
        target: &SimpleAssignmentTarget<'_>,
    ) -> Register {
        let write_source = self.owner.source_delimiter(
            value.left.span().end,
            value.right.span().start,
            value
                .operator
                .as_str()
                .chars()
                .next()
                .expect("assignment operator"),
        );
        // A compound assignment reads the name at once; a plain one is settled where its right
        // side reads the name before any guest code runs, or runs none.
        let settled = value.operator != AssignmentOperator::Assign
            || matches!(target, SimpleAssignmentTarget::AssignmentTargetIdentifier(identifier)
                if self.strict_global_name_settled(&value.right, identifier.name.as_str()));
        let reference = self.prepare_assignment_reference_settled(target, settled);
        if let AssignmentReference::Abrupt(result) = reference {
            return result;
        }
        let operator = value.operator as u8;
        if operator == 0 {
            return self.plain_assignment(value, reference, write_source);
        }
        let reference = self.canonicalize_assignment_reference(reference, true);
        let old = self.load_assignment_reference(reference);
        if (LOGICAL_OR_ASSIGN..=LOGICAL_NULLISH_ASSIGN).contains(&operator) {
            return self.logical_assignment(value, reference, old, operator, write_source);
        }
        self.compound_assignment(value, reference, old, operator, write_source)
    }

    /// A plain `=` to a name or a member, whose value is stored after it is computed.
    fn plain_assignment(
        &mut self,
        value: &AssignmentExpression<'_>,
        reference: AssignmentReference,
        write_source: u32,
    ) -> Register {
        // A plain store to a promoted local is a `Move` after the value, so the value is
        // computed straight into the local's register.
        let local = match &reference {
            AssignmentReference::Name {
                atom,
                environment: None,
            } => self.plain_store_register(*atom),
            _ => None,
        };
        let right = match local {
            Some(register) => {
                self.expression_into(&value.right, register);
                register
            }
            None => self.expression(&value.right),
        };
        self.name_anonymous_assignment(value, right);
        self.with_source_offset(write_source, |compiler| {
            compiler.store_assignment_reference(reference, right)
        });
        right
    }

    /// A logical assignment (`&&=`, `||=`, `??=`): the right side is stored only where `old` does not settle it.
    fn logical_assignment(
        &mut self,
        value: &AssignmentExpression<'_>,
        reference: AssignmentReference,
        old: Register,
        operator: u8,
        write_source: u32,
    ) -> Register {
        let skip = self.logical_assignment_skip(operator, old);
        let right = self.expression(&value.right);
        self.name_anonymous_assignment(value, right);
        self.emit(Op::Move, old, right, Register::from_raw(0), 0);
        self.with_source_offset(write_source, |compiler| {
            compiler.store_assignment_reference(reference, old)
        });
        self.patch(skip);
        old
    }

    /// An arithmetic compound assignment (`+=` and the like): the result of `old` and the right side is stored.
    fn compound_assignment(
        &mut self,
        value: &AssignmentExpression<'_>,
        reference: AssignmentReference,
        old: Register,
        operator: u8,
        write_source: u32,
    ) -> Register {
        let right = self.expression(&value.right);
        let result = self.emit_binary(
            u32::from(operator + COMPOUND_TO_BINARY_OFFSET),
            Operand::register(old),
            Operand::register(right),
        );
        self.with_source_offset(write_source, |compiler| {
            compiler.store_assignment_reference(reference, result)
        });
        result
    }

    /// Names `right`, the value of `assignment`, when it is an anonymous function the identifier it writes names.
    fn name_anonymous_assignment(
        &mut self,
        assignment: &AssignmentExpression<'_>,
        right: Register,
    ) {
        if Self::anonymous_function_definition(&assignment.right)
            && let Some(name) = self.assignment_identifier_name(&assignment.left)
        {
            self.emit_function_name(right, name);
        }
    }
}
