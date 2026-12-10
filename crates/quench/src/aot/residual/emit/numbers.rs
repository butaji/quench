//! Number and string operations: the plans of value, number, concatenation, remainder and string-part rows.
use super::super::kinds::{Val, RANK_INT32, RANK_NUMBER};
use super::super::lower::Edge;
use super::super::{kinds, ops};
use super::{Emitter, Held};
use quench_layers::engine::closed::{Absence, ClosedPlans, Rep};
use quench_layers::engine::closed_code::{self as code, ir};
use quench_runtime::bytecode::{ControlFlowLayout, ImmediateRole, Operand, WideInstruction};
use quench_runtime::staged::{Domain, NegativeZero, NumberOperation, Operation, Overflow};

impl<'a, 'f> Emitter<'a, 'f> {
    /// The Number row a value instruction decodes to (`Operation::decode`: `++`/`--`, `+x`, `-x`) as the kinds
    /// at `pc` specialize it (rule 1): its domain is its result's rank (`ops::inc_dec`, `ops::unary` define
    /// it), so an update that stays int32 cannot overflow and one whose result is binary64 steps binary64.
    pub(in crate::aot::residual) fn value_plan(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<ClosedPlans, String> {
        if let Some(part) = self.part_plan(state, instruction)? {
            return Ok(part);
        }
        if self.is_unknown_negation(pc, instruction)? {
            return Ok(ClosedPlans {
                generic: true,
                ..ClosedPlans::default()
            });
        }
        let Some(decoded) = Operation::<u64, ()>::number_of(instruction) else {
            return Ok(ClosedPlans::default());
        };
        if let (Val::Argument, NumberOperation::Unary(unary)) =
            (kinds::register(state, instruction.register_b())?, decoded)
        {
            return self.argument_number_plan(instruction, unary);
        }
        self.update_plan(pc, state, instruction, decoded)
    }

    /// Whether `instruction` is a `!x` the build does not know: a logical not whose result is a boolean, which the
    /// truthiness row answers over the operand's byte or word (`ops::unary`).
    fn is_unknown_negation(&self, pc: usize, instruction: WideInstruction) -> Result<bool, String> {
        Ok(
            instruction.op().immediate_role() == ImmediateRole::UnaryOperator
                && instruction.unary_operator() == oxc_ast::ast::UnaryOperator::LogicalNot as u32
                && self
                    .after(pc)?
                    .get(usize::from(instruction.result_register()))
                    == Some(&Val::Boolean),
        )
    }

    /// `+` of a host string (an argument): the host's conversion at the edge, and the int32 domain's row, which reaches the
    /// general arm past its binary64 one (`float` declines the int32 read).
    fn argument_number_plan(
        &mut self,
        instruction: WideInstruction,
        unary: quench_runtime::staged::numeric::UnaryOperation,
    ) -> Result<ClosedPlans, String> {
        let quench_runtime::staged::numeric::UnaryOperation {
            destination,
            source,
            operation,
            ..
        } = unary;
        let Held::Bytes(bytes, length) =
            self.read(usize::from(instruction.register_b()), &Val::Argument)
        else {
            return Err("an argument without its bytes".into());
        };
        let number = self.edge_call(Edge::StringNumber, &[bytes, length])[0];
        Ok(ClosedPlans {
            number: Some(NumberOperation::Unary(
                quench_runtime::staged::numeric::UnaryOperation {
                    destination,
                    source,
                    operation,
                    domain: Domain::Int32,
                },
            )),
            float: true,
            host: Some((number, Rep::Float64)),
            ..ClosedPlans::default()
        })
    }

    /// The plan of an update or unary operator on its operand's kinds (rule 1): its domain is its result's rank, so an
    /// int32 update that stays int32 cannot overflow, and one whose result is binary64 steps binary64.
    fn update_plan(
        &mut self,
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
        Ok(
            match self.number_in_domain(state, instruction, decoded, int)? {
                Some(number) => ClosedPlans {
                    number: Some(number),
                    float: !int,
                    ..ClosedPlans::default()
                },
                None => ClosedPlans::default(),
            },
        )
    }

    /// The operation `decoded` takes in its domain: an update checks its int32 step (`inc_dec_overflow`), a unary takes
    /// the domain, `~` of an int32 and ToNumeric stay as decoded; any other operation has no plan.
    fn number_in_domain(
        &self,
        state: &[Val],
        instruction: WideInstruction,
        decoded: NumberOperation,
        int: bool,
    ) -> Result<Option<NumberOperation>, String> {
        let domain = if int { Domain::Int32 } else { Domain::Float64 };
        Ok(Some(match decoded {
            NumberOperation::IncDec(operation) => {
                NumberOperation::IncDec(quench_runtime::staged::numeric::IncDecOperation {
                    overflow: self.inc_dec_overflow(state, instruction, operation.decrement)?,
                    ..operation
                })
            }
            NumberOperation::Unary(operation) => {
                NumberOperation::Unary(quench_runtime::staged::numeric::UnaryOperation {
                    domain,
                    ..operation
                })
            }
            // `~` of an int32 (`ops::unary` defines no other) is the row as decoded.
            NumberOperation::BitwiseNot(quench_runtime::staged::numeric::BitwiseNotOperation {
                ..
            }) if int => decoded,
            // ToNumeric of a number (a postfix update's old value) is the number, as decoded.
            NumberOperation::ToNumeric(quench_runtime::staged::numeric::ToNumericOperation {
                ..
            }) => decoded,
            _ => return Ok(None),
        }))
    }

    /// Whether an update's int32 step can leave int32, so it is checked (`ops::inc_dec`): an operand whose range the step
    /// does not keep inside int32, unless the counter's or the steps' proof covers it.
    fn inc_dec_overflow(
        &self,
        state: &[Val],
        instruction: WideInstruction,
        decrement: bool,
    ) -> Result<Overflow, String> {
        let operand = instruction.register_b();
        let overflows = ops::update_overflows(&kinds::register(state, operand)?, decrement);
        let unproven = overflows
            && match decrement {
                true => !self.counter_decrement_held(operand),
                false => !self.steps_covered_key(self.at, operand),
            };
        Ok(match unproven {
            true => Overflow::Exit,
            false => Overflow::Impossible,
        })
    }

    /// The answer of the comparison a jump at `pc` makes, where its operands' kinds decide it (`ops::decided_comparison`).
    pub(super) fn decided_comparison(
        &self,
        pc: usize,
        instruction: WideInstruction,
    ) -> Option<bool> {
        let cx = self.context();
        let state = &*self.kinds.states.get(pc)?;
        let left = kinds::operand(&cx, state, instruction.operand_b()).ok()?;
        let right = kinds::operand(&cx, state, instruction.operand_c()).ok()?;
        ops::decided(cx.facts, instruction.binary_operator_field(), &left, &right)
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
            && ops::compared_rank(instruction.binary_operator(), &left, &right).is_some()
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
                    mode: quench_runtime::staged::ArithmeticMode::Canonical,
                },
            )),
            float: true,
            host: Some((value, Rep::Float64)),
            ..ClosedPlans::default()
        })
    }

    /// The binary64 of a Number operand.
    pub(super) fn binary64(
        &mut self,
        state: &[Val],
        operand: Operand,
    ) -> Result<ir::Value, String> {
        match self.operand(state, operand)? {
            (Held::Number(value, rank), _) => Ok(self.widen(value, rank, RANK_NUMBER)),
            (_, kind) => Err(format!("a binary64 of {kind:?}")),
        }
    }

    /// Whether `instruction` is a string chain's part (ToString of a primitive, `ops::unary`) of a string held as its
    /// bytes, which is its own part: the bytes go to the result here, and no row runs.
    pub(in crate::aot::residual) fn bytes_part(
        &mut self,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<bool, String> {
        if !string_part(instruction) {
            return Ok(false);
        }
        let source = instruction.register_b();
        let kind = kinds::register(state, source)?;
        let held = self.read(usize::from(source), &kind);
        if !matches!(held, Held::Bytes(..)) {
            return Ok(false);
        }
        self.write(usize::from(instruction.result_register()), &kind, held);
        Ok(true)
    }

    /// The plan of a string chain's part (ToString of a primitive, `ops::unary`): the part's own value, which its
    /// piece converts where the concatenation is written, as the row's general arm.
    pub(in crate::aot::residual) fn part_plan(
        &mut self,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<Option<ClosedPlans>, String> {
        if !string_part(instruction) {
            return Ok(None);
        }
        let source = instruction.register_b();
        let held = self.read(usize::from(source), &kinds::register(state, source)?);
        let host = match super::super::register_emit::rep_of(held) {
            (Some(word), rep) => (word, rep),
            (None, rep) => (code::constant(self.b, self.module.pointer, 0), rep),
        };
        Ok(Some(ClosedPlans {
            host: Some(host),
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
            operation @ NumberOperation::IntCase(
                quench_runtime::staged::numeric::IntCaseOperation { source, .. },
            ),
        ) = Operation::<u64, ()>::number_of(instruction)
        {
            return self.int_case_plan(state, source, operation);
        }
        self.binary_number(pc, state, instruction)
    }

    /// The Number operation of a `Binary` at `pc` on its operands' kinds (`ops::number`, which the analysis defines its
    /// kind by). An arithmetic operator, or its specialized form (`NumericAdd`, `NumericMultiply`), is typed the same way
    /// (`ops::value`); any other binary operator or a conditional jump has none.
    fn binary_number(
        &self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Option<NumberOperation> {
        let op = instruction.op();
        let arithmetic = ops::arithmetic(instruction);
        if !arithmetic
            && (op.immediate_role() != ImmediateRole::BinaryOperator
                || op.control_flow_layout() == ControlFlowLayout::ConditionalJump)
        {
            return None;
        }
        let cx = self.context();
        let kinds = ops::numeric_pair(
            instruction.binary_operator(),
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

    /// The int32 arm of a dense `switch`'s case slot (`operation`) on its discriminant `source`: planned where the
    /// discriminant's kind is an int32, else not at all.
    fn int_case_plan(
        &self,
        state: &[Val],
        source: Operand,
        operation: NumberOperation,
    ) -> Option<NumberOperation> {
        let cx = self.context();
        (kinds::operand(&cx, state, source).ok()?.rank() == Some(RANK_INT32)).then_some(operation)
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
            Some(NumberOperation::Bitwise(
                quench_runtime::staged::numeric::BitwiseOperation { .. }
            ))
        ) && [instruction.operand_b(), instruction.operand_c()]
            .into_iter()
            .all(|operand| {
                kinds::operand(&cx, state, operand)
                    .is_ok_and(|kind| super::super::reals::truncates(&kind))
            })
    }
}

/// Whether `instruction` is a string chain's part: ToString of a primitive (`ops::unary`).
fn string_part(instruction: WideInstruction) -> bool {
    instruction.op().immediate_role() == ImmediateRole::UnaryOperator
        && [
            quench_runtime::bytecode::UNARY_ADD_OPERAND_STRING,
            quench_runtime::bytecode::UNARY_TO_STRING_PRIMITIVE,
        ]
        .contains(&instruction.unary_operator())
}
