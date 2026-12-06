//! The Number plans of one residual function: the rows an arithmetic, unary or comparison instruction runs on its
//! operands' kinds (`ops::number`), and the kinds that decide a comparison or an absence.
use super::*;

impl Emitter<'_, '_> {
    /// How the operator at `instruction` reads an operand that may be absent (`ops::absence`).
    pub(in crate::aot::residual) fn absence(&self, state: &[Val], instruction: WideInstruction) -> Absence {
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
    pub(in crate::aot::residual) fn compares(&self, state: &[Val], instruction: WideInstruction) -> bool {
        let cx = self.context();
        let (Ok(left), Ok(right)) = (
            kinds::operand(&cx, state, instruction.operand_b()),
            kinds::operand(&cx, state, instruction.operand_c()),
        ) else {
            return false;
        };
        left != Val::Unset
            && right != Val::Unset
            && ops::compared_rank(instruction.binary_operator(), &left, &right).is_some()
    }

    /// The plan of a binary64 `%` (`ops::number`'s `Remainder` in `Domain::Float64`): the edge row's remainder of
    /// its operands' binary64s, as the row's general arm, which its declined int32 reads (`float`) reach.
    pub(in crate::aot::residual) fn remainder_plan(
        &mut self,
        state: &[Val],
        number: NumberOperation,
    ) -> Result<ClosedPlans, String> {
        let NumberOperation::Remainder(quench_runtime::staged::numeric::RemainderOperation {
            destination,
            left,
            right,
            ..
        }) = number
        else {
            return Err("a remainder plan of no remainder".into());
        };
        let operands = [self.binary64(state, left)?, self.binary64(state, right)?];
        let value = self.edge_call(Edge::NumberRemainder, &operands)[0];
        let (domain, zero, divisor_nonzero) = (Domain::Int32, NegativeZero::Exit, false);
        Ok(ClosedPlans {
            number: Some(NumberOperation::Remainder(
                quench_runtime::staged::numeric::RemainderOperation {
                    destination,
                    left,
                    right,
                    domain,
                    zero,
                    divisor_nonzero,
                },
            )),
            float: true,
            host: Some((value, Rep::Float64)),
            ..ClosedPlans::default()
        })
    }

    /// The binary64 of a Number operand.
    fn binary64(&mut self, state: &[Val], operand: Operand) -> Result<ir::Value, String> {
        match self.operand(state, operand)? {
            (Held::Number(value, rank), _) => Ok(self.widen(value, rank, RANK_NUMBER)),
            (_, kind) => Err(format!("a binary64 of {kind:?}")),
        }
    }

    /// The plan of a value instruction's Number row (`ops::inc_dec`, `ops::unary`): a host string's conversion, `!x` the
    /// build does not know, else the Number operation the kinds at `pc` specialize (rule 1). Its domain is its result's
    /// rank, so an update that stays int32 cannot overflow and one whose result is binary64 steps binary64.
    pub(in crate::aot::residual) fn value_plan(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<ClosedPlans, String> {
        if let Some(part) = self.part_plan(state, instruction)? {
            return Ok(part);
        }
        if self.logical_not_of_unknown(pc, instruction)? {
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
        self.domain_plan(pc, state, instruction, decoded)
    }

    /// The plan of a Number row over the ranks its operand and its result hold: `decoded` as its domain's row
    /// (`specialized_number`), in binary64 unless both are int32.
    fn domain_plan(
        &self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
        decoded: NumberOperation,
    ) -> Result<ClosedPlans, String> {
        let source = kinds::register(state, instruction.register_b())?.held_rank();
        let result = self
            .after(pc)?
            .get(usize::from(instruction.result_register()))
            .and_then(Val::rank);
        let (Some(source), Some(result)) = (source, result) else {
            return Ok(ClosedPlans::default());
        };
        let int = source == RANK_INT32 && result == RANK_INT32;
        let domain = if int { Domain::Int32 } else { Domain::Float64 };
        let Some(number) = specialized_number(decoded, int, domain) else {
            return Ok(ClosedPlans::default());
        };
        Ok(ClosedPlans {
            number: Some(number),
            float: !int,
            ..ClosedPlans::default()
        })
    }

    /// Whether `instruction` is `!x` of an operand the build does not know, with a Boolean result: the truthiness row over
    /// the operand's byte or word (`ops::unary`).
    fn logical_not_of_unknown(
        &mut self,
        pc: usize,
        instruction: WideInstruction,
    ) -> Result<bool, String> {
        Ok(
            instruction.op().immediate_role() == ImmediateRole::UnaryOperator
                && instruction.unary_operator() == oxc_ast::ast::UnaryOperator::LogicalNot as u32
                && self
                    .after(pc)?
                    .get(usize::from(instruction.result_register()))
                    == Some(&Val::Boolean),
        )
    }

    /// `+` of a host string (an argument) is the host's conversion at the edge, the row's general arm.
    fn argument_number_plan(
        &mut self,
        state: &[Val],
        instruction: WideInstruction,
        decoded: NumberOperation,
    ) -> Result<Option<ClosedPlans>, String> {
        let argument = kinds::register(state, instruction.register_b())?;
        let (
            Val::Argument,
            NumberOperation::Unary(numeric::UnaryOperation {
                destination,
                source,
                operation,
                ..
            }),
        ) = (argument, decoded)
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
            number: Some(NumberOperation::Unary(numeric::UnaryOperation {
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

    /// The Number operation a numeric `Binary` at `pc` is on its operands' kinds (`ops::number`, which the
    /// analysis defines its kind by), for its staged row to run (`closed::ClosedPlans::number`).
    pub(in crate::aot::residual) fn number_plan(
        &self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Option<NumberOperation> {
        // A dense `switch`'s case slot of an int32 discriminant: the int32 arm of the row.
        if let Some(
            operation @ NumberOperation::IntCase(numeric::IntCaseOperation { source, .. }),
        ) = Operation::<u64, ()>::number_of(instruction)
        {
            let cx = self.context();
            return (kinds::operand(&cx, state, source).ok()?.rank() == Some(RANK_INT32))
                .then_some(operation);
        }
        if !is_numeric_binary(instruction) {
            return None;
        }
        let cx = self.context();
        let operator = instruction.binary_operator();
        let pair = ops::numeric_pair(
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
            (&pair.0, &pair.1),
            constants,
            cx.bodies.truncated(cx.function, pc),
        )
        .map(|(operation, _)| operation)
    }

    /// Whether the bitwise operator at `instruction` converts every binary64 operand by its truncation alone
    /// (`reals::truncates`), so its row needs no range test (`closed::ClosedPlans::truncated`).
    pub(in crate::aot::residual) fn truncating(&self, state: &[Val], instruction: WideInstruction) -> bool {
        let cx = self.context();
        matches!(
            Operation::<u64, ()>::number_of(instruction),
            Some(NumberOperation::Bitwise(
                quench_runtime::staged::numeric::BitwiseOperation { .. }
            ))
        ) && [instruction.operand_b(), instruction.operand_c()]
            .into_iter()
            .all(|operand| {
                kinds::operand(&cx, state, operand).is_ok_and(|kind| reals::truncates(&kind))
            })
    }
}

/// Whether `instruction` is a numeric binary row: an arithmetic one, or a binary operator that is not a conditional jump.
fn is_numeric_binary(instruction: WideInstruction) -> bool {
    let arithmetic = matches!(
        Operation::<u64, ()>::number_of(instruction),
        Some(NumberOperation::Arithmetic(
            numeric::ArithmeticOperation { .. }
        ))
    );
    let op = instruction.op();
    arithmetic
        || (op.immediate_role() == ImmediateRole::BinaryOperator
            && op.control_flow_layout() != ControlFlowLayout::ConditionalJump)
}

/// `decoded` as its domain's row: an update cannot overflow, a unary takes `domain`, `~` of an int32 and ToNumeric stay
/// as decoded, and any other operation has no row here.
fn specialized_number(
    decoded: NumberOperation,
    int: bool,
    domain: Domain,
) -> Option<NumberOperation> {
    Some(match decoded {
        NumberOperation::IncDec(numeric::IncDecOperation {
            destination,
            source,
            decrement,
            ..
        }) => NumberOperation::IncDec(numeric::IncDecOperation {
            destination,
            source,
            decrement,
            overflow: Overflow::Impossible,
        }),
        NumberOperation::Unary(numeric::UnaryOperation {
            destination,
            source,
            operation,
            ..
        }) => NumberOperation::Unary(numeric::UnaryOperation {
            destination,
            source,
            operation,
            domain,
        }),
        // `~` of an int32 (`ops::unary` defines no other) is the row as decoded.
        NumberOperation::BitwiseNot(numeric::BitwiseNotOperation { .. }) if int => decoded,
        // ToNumeric of a number (a postfix update's old value) is the number, as decoded.
        NumberOperation::ToNumeric(numeric::ToNumericOperation { .. }) => decoded,
        _ => return None,
    })
}
