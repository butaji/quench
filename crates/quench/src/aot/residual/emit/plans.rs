//! The plans of a residual instruction's operator row, decided by the kinds at its pc: the Number
//! operation a row runs, the host value a string part or concatenation carries, and whether an
//! operator's operands can be absent or compared.
use super::*;
use quench_runtime::staged::numeric::{
    ArithmeticOperation, BitwiseNotOperation, BitwiseOperation, IncDecOperation, IntCaseOperation,
    ToNumericOperation, UnaryOperation,
};

impl Emitter<'_, '_> {
    /// The plan of an instruction's value row (`ops::number` and its domain): a Number row of its result's rank (rule 1),
    /// the host's conversion of an argument, or the truthiness row of `!x`.
    pub(in crate::aot::residual) fn value_plan(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<ClosedPlans, String> {
        if let Some(part) = self.part_plan(state, instruction)? {
            return Ok(part);
        }
        // `!x` the build does not know: the truthiness row over the operand's byte or word (`ops::unary`).
        if self.is_boolean_truthiness(pc, instruction)? {
            return Ok(ClosedPlans {
                generic: true,
                ..ClosedPlans::default()
            });
        }
        let Some(decoded) = Operation::<u64, ()>::number_of(instruction) else {
            return Ok(ClosedPlans::default());
        };
        if let Some(plan) = self.argument_number_plan(state, instruction, decoded)? {
            return Ok(plan);
        }
        let Some(int) = self.int_row(pc, state, instruction)? else {
            return Ok(ClosedPlans::default());
        };
        let domain = if int { Domain::Int32 } else { Domain::Float64 };
        let Some(number) = domain_operation(decoded, int, domain) else {
            return Ok(ClosedPlans::default());
        };
        Ok(ClosedPlans {
            number: Some(number),
            float: !int,
            ..ClosedPlans::default()
        })
    }

    /// Whether the row at `pc` works in int32: its operand and its result both hold int32s. `None` where the kinds hold
    /// either as no number.
    fn int_row(
        &self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<Option<bool>, String> {
        let source = kinds::register(state, instruction.register_b())?.held_rank();
        let result = self
            .after(pc)?
            .get(usize::from(instruction.result_register()))
            .and_then(Val::rank);
        Ok(match (source, result) {
            (Some(source), Some(result)) => Some(source == RANK_INT32 && result == RANK_INT32),
            _ => None,
        })
    }

    /// Whether the instruction at `pc` is `!x` whose result the kinds hold as a boolean: its truthiness row reads the
    /// operand's byte or word (`ops::unary`).
    fn is_boolean_truthiness(
        &self,
        pc: usize,
        instruction: WideInstruction,
    ) -> Result<bool, String> {
        let logical_not = instruction.op().immediate_role() == ImmediateRole::UnaryOperator
            && instruction.unary_operator() == oxc_ast::ast::UnaryOperator::LogicalNot as u32;
        Ok(logical_not
            && self
                .after(pc)?
                .get(usize::from(instruction.result_register()))
                == Some(&Val::Boolean))
    }

    /// The plan of `+` of a host string (an argument) is the host's conversion at the edge, the row's general arm.
    fn argument_number_plan(
        &mut self,
        state: &[Val],
        instruction: WideInstruction,
        decoded: NumberOperation,
    ) -> Result<Option<ClosedPlans>, String> {
        let (
            Val::Argument,
            NumberOperation::Unary(UnaryOperation {
                destination,
                source,
                operation,
                ..
            }),
        ) = (kinds::register(state, instruction.register_b())?, decoded)
        else {
            return Ok(None);
        };
        let Held::Bytes(bytes, length) =
            self.read(usize::from(instruction.register_b()), &Val::Argument)
        else {
            return Err("an argument without its bytes".into());
        };
        let number = self.edge_call(Edge::StringNumber, &[bytes, length])[0];
        // The int32 domain's row reaches the general arm past its binary64 one (`float` declines the int32 read).
        Ok(Some(ClosedPlans {
            number: Some(NumberOperation::Unary(UnaryOperation {
                destination,
                source,
                operation,
                domain: Domain::Int32,
            })),
            float: true,
            host: Some((number, Rep::Float64)),
            ..ClosedPlans::default()
        }))
    }

    /// The plan of a `+` whose value is a concatenation the build holds as Static pieces (`Val::Concat`): each
    /// operand's value captured as its piece, and the row's general arm defining the Static value.
    pub(in crate::aot::residual) fn concat_plan(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<Option<ClosedPlans>, String> {
        let Some(result) = instruction.defined_register() else {
            return Ok(None);
        };
        if !matches!(
            self.after(pc)?.get(usize::from(result)),
            Some(Val::Concat(_))
        ) {
            return Ok(None);
        }
        for (side, operand) in [
            (0u8, instruction.operand_b()),
            (1u8, instruction.operand_c()),
        ] {
            let (held, kind) = self.operand(state, operand)?;
            self.capture(pc as u32, side, held, &kind);
        }
        let placeholder = code::constant(self.b, self.module.pointer, 0);
        Ok(Some(ClosedPlans {
            number: Operation::<u64, ()>::number_of(instruction),
            float: true,
            host: Some((placeholder, Rep::Static)),
            ..ClosedPlans::default()
        }))
    }

    /// The plan of a string chain's part (ToString of a primitive, `ops::unary`): the part's own value, which its
    /// piece converts where the concatenation is written, as the row's general arm.
    pub(in crate::aot::residual) fn part_plan(
        &mut self,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<Option<ClosedPlans>, String> {
        if instruction.op().immediate_role() != ImmediateRole::UnaryOperator {
            return Ok(None);
        }
        let operator = instruction.unary_operator();
        if operator != quench_runtime::bytecode::UNARY_ADD_OPERAND_STRING
            && operator != quench_runtime::bytecode::UNARY_TO_STRING_PRIMITIVE
        {
            return Ok(None);
        }
        let source = instruction.register_b();
        let held = self.read(usize::from(source), &kinds::register(state, source)?);
        if matches!(held, Held::Bytes(..)) {
            return Err("a string part of a host string's bytes".into());
        }
        let host = match super::super::register_emit::rep_of(held) {
            (Some(word), rep) => (word, rep),
            (None, rep) => (code::constant(self.b, self.module.pointer, 0), rep),
        };
        Ok(Some(ClosedPlans {
            host: Some(host),
            ..ClosedPlans::default()
        }))
    }

    /// The Number operation a numeric row at `pc` is on its operands' kinds (`ops::number`, which the analysis defines
    /// its kind by), for its staged row to run (`closed::ClosedPlans::number`).
    pub(in crate::aot::residual) fn number_plan(
        &self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Option<NumberOperation> {
        if let Some(operation @ NumberOperation::IntCase(IntCaseOperation { source, .. })) =
            Operation::<u64, ()>::number_of(instruction)
        {
            return self.int_case_plan(state, operation, source);
        }
        self.binary_number_plan(pc, state, instruction)
    }

    /// A dense `switch`'s case slot of an int32 discriminant: the int32 arm of the row.
    fn int_case_plan(
        &self,
        state: &[Val],
        operation: NumberOperation,
        source: Operand,
    ) -> Option<NumberOperation> {
        let cx = self.context();
        (kinds::operand(&cx, state, source).ok()?.rank() == Some(RANK_INT32)).then_some(operation)
    }

    /// The Number operation of a binary operator's row on its operands' kinds: an arithmetic operator, or its specialized
    /// form (`NumericAdd`, `NumericMultiply`), which the analysis types by the same `ops::number` (`ops::value`).
    fn binary_number_plan(
        &self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Option<NumberOperation> {
        let op = instruction.op();
        let arithmetic = matches!(
            Operation::<u64, ()>::number_of(instruction),
            Some(NumberOperation::Arithmetic(ArithmeticOperation { .. }))
        );
        if !arithmetic
            && (op.immediate_role() != ImmediateRole::BinaryOperator
                || op.control_flow_layout() == ControlFlowLayout::ConditionalJump)
        {
            return None;
        }
        let cx = self.context();
        let operator = instruction.binary_operator();
        let kinds = ops::numeric_pair(
            operator,
            &kinds::operand(&cx, state, instruction.operand_b()).ok()?,
            &kinds::operand(&cx, state, instruction.operand_c()).ok()?,
        );
        let constants = [
            ops::constant_number(&cx, instruction.operand_b()),
            ops::constant_number(&cx, instruction.operand_c()),
        ];
        ops::number(
            instruction,
            (&kinds.0, &kinds.1),
            constants,
            cx.bodies.truncated(cx.function, pc),
        )
        .map(|(operation, _)| operation)
    }

    /// How the operator at `instruction` reads an operand that may be absent (`ops::absence`).
    pub(in crate::aot::residual) fn absence(
        &self,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Absence {
        let cx = self.context();
        let kind = |operand| kinds::operand(&cx, state, operand).unwrap_or(Val::Unset);
        ops::absence(
            instruction,
            [
                &kind(instruction.operand_b()),
                &kind(instruction.operand_c()),
            ],
        )
    }

    /// Whether a binary operator compares two values its kinds hold as numbers or addresses (`ops::comparison`).
    pub(in crate::aot::residual) fn compares(
        &self,
        state: &[Val],
        instruction: WideInstruction,
    ) -> bool {
        let cx = self.context();
        let (Ok(left), Ok(right)) = (
            kinds::operand(&cx, state, instruction.operand_b()),
            kinds::operand(&cx, state, instruction.operand_c()),
        ) else {
            return false;
        };
        left != Val::Unset
            && right != Val::Unset
            && ops::comparison(instruction.binary_operator(), &left, &right).is_ok()
    }

    /// Whether the bitwise operator at `instruction` converts every binary64 operand by its truncation alone
    /// (`reals::truncates`), so its row needs no range test (`closed::ClosedPlans::truncated`).
    pub(in crate::aot::residual) fn truncating(
        &self,
        state: &[Val],
        instruction: WideInstruction,
    ) -> bool {
        let cx = self.context();
        matches!(
            Operation::<u64, ()>::number_of(instruction),
            Some(NumberOperation::Bitwise(BitwiseOperation { .. }))
        ) && [instruction.operand_b(), instruction.operand_c()]
            .into_iter()
            .all(|operand| {
                kinds::operand(&cx, state, operand)
                    .is_ok_and(|kind| super::super::reals::truncates(&kind))
            })
    }
}

/// The Number operation a decoded row keeps in `domain`, as the kinds at its pc specialize it (rule 1): an update
/// cannot overflow, a unary keeps its domain, and `~` of an int32 or a ToNumeric of a number is the row as decoded.
/// `None` for a row the kinds do not plan.
fn domain_operation(
    decoded: NumberOperation,
    int: bool,
    domain: Domain,
) -> Option<NumberOperation> {
    Some(match decoded {
        NumberOperation::IncDec(IncDecOperation {
            destination,
            source,
            decrement,
            ..
        }) => NumberOperation::IncDec(IncDecOperation {
            destination,
            source,
            decrement,
            overflow: Overflow::Impossible,
        }),
        NumberOperation::Unary(UnaryOperation {
            destination,
            source,
            operation,
            ..
        }) => NumberOperation::Unary(UnaryOperation {
            destination,
            source,
            operation,
            domain,
        }),
        NumberOperation::BitwiseNot(BitwiseNotOperation { .. }) if int => decoded,
        NumberOperation::ToNumeric(ToNumericOperation { .. }) => decoded,
        _ => return None,
    })
}
