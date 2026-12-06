//! The value and local-slot decodes of `Operation`: the register-value operations, unary operators,
//! and the local slot accesses.

use super::*;
use crate::staged::numeric::{
    BitwiseNotOperation, IncDecOperation, ToNumericOperation, UnaryOperation,
};

impl<W, P> Operation<W, P> {
    /// The value-level operations of `decode`.
    #[inline(always)]
    // HAND-WRITTEN [dispatches per opcode or row]
    // Why: per-opcode match that maps LoadThis, LoadCallee and coercion opcodes to value rows by hand.
    // Delete by: decode the row with Operation decode; the value rows in staged/decode.rs should own this opcode map.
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
            _ => return Self::decode_number_or_capture(instruction),
        })
    }

    /// The Number operations and the capture read of `decode_value`: a numeric conversion or increment, and a
    /// `LoadCapture` whose record leaves its result flags to the frame.
    #[inline]
    fn decode_number_or_capture(instruction: WideInstruction) -> Option<Self> {
        Some(match instruction.op() {
            Op::ToNumeric => Self::Number(NumberOperation::ToNumeric(ToNumericOperation {
                destination: instruction.result_register(),
                source: instruction.register_b(),
            })),
            Op::IncDec => Self::decode_inc_dec(instruction)?,
            Op::LoadCapture if instruction.result_flags() == 0 => Self::LoadCapture {
                destination: instruction.result_register(),
                depth: instruction.capture_depth(),
                slot: instruction.capture_slot(),
                root: false,
            },
            _ => return None,
        })
    }

    /// The `IncDec` record as its Number operation, or as the increment of a numeric local target.
    #[inline]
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
                local,
                source: instruction.register_b(),
                decrement,
            },
        })
    }

    /// The unary operators of `decode_value`.
    #[inline(always)]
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
        Self::decode_unary_operator(destination, source, operator)
    }

    /// The unary `operator` of a `Unary` record that is no `typeof` test, over the registers `destination` and
    /// `source`, as the operation it denotes.
    #[inline]
    fn decode_unary_operator(destination: Register, source: Register, operator: u32) -> Self {
        match operator {
            #[cfg(not(stencil_build))]
            _ if operator == crate::vm::operations::unary_operator::LogicalNot => {
                Self::LogicalNot {
                    destination,
                    source,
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
    #[inline]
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
    #[inline(always)]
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
    #[inline(always)]
    // HAND-WRITTEN [dispatches per opcode or row]
    // Why: per-opcode match mapping plain and checked local loads and stores to their rows by hand.
    // Delete by: a slot and register query on the staged row (staged/effects.rs) replaces this opcode match.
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
}
