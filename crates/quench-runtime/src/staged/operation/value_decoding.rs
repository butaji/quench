//! The value and local-slot decodes of `Operation`: the register-value operations, unary operators,
//! and the local slot accesses.

use super::*;
use crate::staged::numeric::{
    BitwiseNotOperation, IncDecOperation, IntCaseOperation, ToNumericOperation, UnaryOperation,
};
use crate::vm::operations::equality_operator;

impl<W, P> Operation<W, P> {
    /// The value-level operations of `decode`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn decode_value(instruction: WideInstruction) -> Option<Self> {
        Some(match instruction.op() {
            Op::LoadThis => Self::LoadThis {
                destination: instruction.result_register(),
            },
            Op::LoadCallee => Self::LoadCallee {
                destination: instruction.result_register(),
            },
            Op::RequireObjectCoercible => Self::RequireObjectCoercible {
                register: instruction.register_b(),
            },
            Op::RequireIteratorResult => Self::RequireIteratorResult {
                register: instruction.register_b(),
            },
            Op::StoreCapture => Self::StoreCapture {
                source: instruction.register_a(),
                depth: instruction.capture_depth(),
                slot: instruction.capture_slot(),
            },
            Op::Unary => Self::decode_unary(instruction),
            Op::ToNumeric => Self::Number(NumberOperation::ToNumeric(ToNumericOperation {
                destination: instruction.result_register(),
                source: instruction.register_b(),
            })),
            Op::IncDec => Self::decode_inc_dec(instruction)?,
            _ => return Self::decode_capture(instruction),
        })
    }

    /// The capture read `decode_value` leaves its other rows to: a `LoadCapture` whose record leaves its result
    /// flags to the frame; `None` for any other row.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn decode_capture(instruction: WideInstruction) -> Option<Self> {
        if instruction.op().traits().has(crate::bytecode::Traits::CAPTURE_LOAD) && instruction.result_flags() == 0 {
            Some(Self::LoadCapture {
                destination: instruction.result_register(),
                depth: instruction.capture_depth(),
                slot: instruction.capture_slot(),
                root: false,
            })
        } else {
            None
        }
    }


    /// The `IncDec` record as its Number operation, or as the increment of a numeric local target.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn decode_inc_dec(instruction: WideInstruction) -> Option<Self> {
        let decrement = instruction.boolean_flag()?;
        Some(match instruction.numeric_local_target() {
            None => Self::Number(NumberOperation::IncDec(IncDecOperation {
                destination: instruction.result_register(),
                source: instruction.register_b(),
                decrement,
                overflow: Overflow::Exit,
            })),
            Some(local) => Self::IncDecLocal {
                local: Register::from_raw(local),
                source: instruction.register_b(),
                decrement,
            },
        })
    }

    /// The unary operators of `decode_value`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn decode_unary(instruction: WideInstruction) -> Self {
        let (destination, source) = (instruction.result_register(), instruction.register_b());
        let operator = instruction.unary_operator();
        if let Some((index, negated)) = crate::bytecode::typeof_test(operator) {
            return Self::TypeofTest {
                destination,
                source,
                index: index as u64,
                negated,
            };
        }
        Self::decode_unary_operator(
            destination,
            source,
            operator,
            TruthRule::from_flag(u16::from(
                instruction
                    .boolean_field(crate::bytecode::InstructionField::C)
                    .unwrap_or(false),
            )),
        )
    }

    /// The unary `operator` of a `Unary` record that is no `typeof` test, over the registers `destination` and
    /// `source`, as the operation it denotes.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn decode_unary_operator(
        destination: Register,
        source: Register,
        operator: u32,
        truth: TruthRule,
    ) -> Self {
        match operator {
            #[cfg(not(stencil_build))]
            _ if operator == crate::vm::operations::unary_operator::LogicalNot => {
                Self::LogicalNot {
                    destination,
                    source,
                    truth,
                }
            }
            #[cfg(not(stencil_build))]
            _ if operator == crate::vm::operations::unary_operator::Typeof => Self::TypeofString {
                destination,
                source,
            },
            _ if operator == crate::bytecode::UNARY_TYPEOF_INDEX => Self::TypeofIndex {
                destination,
                source,
            },
            _ => Self::decode_arithmetic_unary(destination, source, operator),
        }
    }

    /// The Number unary operators and `void` of a `Unary` record; any other operator is the VM's `Unary`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn decode_arithmetic_unary(destination: Register, source: Register, operator: u32) -> Self {
        match operator {
            #[cfg(not(stencil_build))]
            _ if operator == crate::vm::operations::unary_operator::BitwiseNot => {
                Self::Number(NumberOperation::BitwiseNot(BitwiseNotOperation {
                    destination,
                    source: Operand::register(source),
                }))
            }
            #[cfg(not(stencil_build))]
            _ if operator == crate::vm::operations::unary_operator::UnaryNegation => {
                Self::number_unary(
                    destination,
                    source,
                    crate::vm::operations::NumberUnary::Negate,
                )
            }
            #[cfg(not(stencil_build))]
            _ if operator == crate::vm::operations::unary_operator::UnaryPlus => {
                Self::number_unary(
                    destination,
                    source,
                    crate::vm::operations::NumberUnary::Plus,
                )
            }
            #[cfg(not(stencil_build))]
            _ if operator == crate::vm::operations::unary_operator::Void => {
                Self::Void { destination }
            }
            _ => Self::Unary {
                destination,
                source,
                operator,
            },
        }
    }

    /// `operation` of a Number `source` in the int32 domain: an int32 operand decides it, a double
    /// or a value no Number leaves to the frame's miss edge (`Unary`'s arm).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn number_unary(
        destination: Register,
        source: Register,
        operation: crate::vm::operations::NumberUnary,
    ) -> Self {
        Self::Number(NumberOperation::Unary(UnaryOperation {
            destination,
            source: Operand::register(source),
            operation,
            domain: Domain::Int32,
        }))
    }

    /// The local-slot operations of `decode`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn decode_local(instruction: WideInstruction) -> Option<Self> {
        Some(match instruction.op() {
            Op::LoadLocalPlain => Self::LoadLocalPlain {
                destination: instruction.result_register(),
                slot: window_slot(instruction.imm()),
            },
            Op::StoreLocalPlain => Self::StoreLocalPlain {
                source: instruction.register_a(),
                slot: window_slot(instruction.imm()),
                result: instruction.optional_register_b(),
            },
            Op::LoadLocal => Self::LoadLocalChecked {
                destination: instruction.result_register(),
                slot: window_slot(instruction.imm()),
                numeric: instruction.result_flags() & crate::bytecode::NUMERIC_LOCAL_TARGET != 0,
            },
            Op::StoreLocal => Self::StoreLocalChecked {
                source: instruction.register_a(),
                slot: window_slot(instruction.imm()),
                result: instruction.optional_register_b(),
                initializing: instruction.c() != 0,
            },
            Op::InitializeTdz => Self::InitializeLocal {
                slot: window_slot(instruction.imm()),
            },
            _ => return None,
        })
    }

    /// The `Binary`, `ToPropertyKey` and `JumpBinaryFalse` operations of `decode`; `None` where a `Binary`
    /// carries a result flag (`decode_completed` strips it first).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn decode_generic(instruction: WideInstruction) -> Option<Self> {
        Some(match instruction.op() {
            Op::ToPropertyKey => Self::PropertyKey {
                destination: instruction.result_register(),
                source: instruction.register_b(),
            },
            Op::Binary => return Self::decode_binary(instruction),
            Op::JumpBinaryFalse => Self::decode_compare(instruction),
            Op::IntCaseIndex => return Self::decode_int_case(instruction),
            op => return Self::decode_binary_of(instruction, op.immediate_role().fixed_binary_operator()?),
        })
    }

    /// `IntCaseIndex`: the case slot of register `c` among the `b` dense int labels from `imm`.
    fn decode_int_case(instruction: WideInstruction) -> Option<Self> {
        let count = instruction.element_count();
        if count == 0 {
            return None;
        }
        let minimum = instruction.imm() as i32;
        let maximum = minimum.checked_add(i32::from(count) - 1)?;
        Some(Self::Number(NumberOperation::IntCase(IntCaseOperation {
            destination: instruction.result_register(),
            source: crate::bytecode::Operand::register(instruction.register_c()),
            minimum,
            maximum,
            count,
        })))
    }

    /// `Binary`: an arithmetic, bitwise or relation operator as its Number operation
    /// (`numeric::binary_operation`), equality as its own row, and any other operator the VM's.
    /// Every operand kind decodes; whether a frame asks the VM for a record its words leave is
    /// the frame's (`NumericFrame::general_operators`), not the decode's.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn decode_binary(instruction: WideInstruction) -> Option<Self> {
        Self::decode_binary_of(instruction, instruction.binary_operator())
    }

    /// `decode_binary` of `instruction` under `operator`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn decode_binary_of(instruction: WideInstruction, operator: u32) -> Option<Self> {
        if instruction.result_flags() != 0 {
            return None;
        }
        let destination = instruction.result_register();
        let (left, right) = (instruction.operand_b(), instruction.operand_c());
        if let Some(number) = super::numeric::binary_operation(operator, destination, left, right) {
            return Some(Self::Number(number));
        }
        Some(
            Self::equality_of(instruction, operator).unwrap_or(Self::Binary {
                destination,
                left,
                right,
                operator,
            }),
        )
    }

    /// The Equality reading of an equality `Binary` (`==`, `!=`, `===`, `!==`): the row a tier steps where
    /// the Number relation `decode_binary` gives it leaves the operand pair (a test against `null`,
    /// `undefined`, a Boolean or an object). `None` for any other operator.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn decode_equality(instruction: WideInstruction) -> Option<Self> {
        if instruction.op().immediate_role() != crate::bytecode::ImmediateRole::BinaryOperator {
            return None;
        }
        Self::equality_of(instruction, instruction.binary_operator())
    }

    /// The Equality operation of `instruction` under equality `operator`; `None` for any other operator.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn equality_of(instruction: WideInstruction, operator: u32) -> Option<Self> {
        let (strict, negated) = equality_operator(operator)?;
        Some(Self::Equality {
            destination: instruction.result_register(),
            left: instruction.operand_b(),
            right: instruction.operand_c(),
            strict,
            negated,
        })
    }
}
