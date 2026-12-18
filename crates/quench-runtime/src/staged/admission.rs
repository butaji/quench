//! What a tier asks of an operation before it steps it, as data on the operation: the registers
//! it names, whether it reads the activation's locals, and whether it can leave at the frame's
//! miss edge. A tier decides by these, never by the opcode the operation decoded from.

use super::{NumberOperation, Operation, Register};
use crate::bytecode::{InstructionField, Op, Traits, WideInstruction};
use crate::staged::numeric::{IncDecOperation, ToNumericOperation};

impl<W, P> Operation<W, P> {
    /// The registers of a row over registers, locals and `this` (at most two), which the tier
    /// must hold in its window to step it; `None` for any other row.
    pub const fn registers(&self) -> Option<[Option<Register>; 2]> {
        Some(match *self {
            Self::Move {
                destination,
                source,
            }
            | Self::LogicalNot {
                destination,
                source,
                ..
            }
            | Self::Number(
                NumberOperation::ToNumeric(ToNumericOperation {
                    destination,
                    source,
                })
                | NumberOperation::IncDec(IncDecOperation {
                    destination,
                    source,
                    ..
                }),
            ) => [Some(destination), Some(source)],
            Self::LoadLocalPlain { destination, .. }
            | Self::LoadLocalChecked { destination, .. }
            | Self::LoadThis { destination }
            | Self::Void { destination } => [Some(destination), None],
            Self::StoreLocalPlain { source, result, .. }
            | Self::StoreLocalChecked { source, result, .. } => [Some(source), result],
            Self::InitializeLocal { .. } => [None, None],
            Self::RequireObjectCoercible { register } => [Some(register), None],
            _ => return None,
        })
    }

    /// Whether the row reads or writes the activation's local slots (`Frame::load_local`), which a
    /// numeric region's activation has none of.
    pub const fn uses_locals(&self) -> bool {
        matches!(
            self,
            Self::LoadLocalPlain { .. }
                | Self::StoreLocalPlain { .. }
                | Self::LoadLocalChecked { .. }
                | Self::StoreLocalChecked { .. }
                | Self::InitializeLocal { .. }
        )
    }

    /// Whether a frame's step of the row can leave at its miss edge: a row that only copies or
    /// defines a constant word never does.
    pub const fn leaves(&self) -> bool {
        !matches!(
            self,
            Self::Move { .. }
                | Self::LoadLocalPlain { .. }
                | Self::StoreLocalPlain { .. }
                | Self::Void { .. }
        )
    }
}

impl Op {
    /// An allocation the lane makes in place, running no guest code: a literal (`compiled_new_object`,
    /// `new_object_pair_in_lane`, `new_array_in_lane`) or a construction by its callee's plan
    /// (`construct_in_lane`). A due collection leaves before it, so native code never collects.
    pub const fn allocates(self) -> bool {
        self.traits().has(Traits::ALLOCATES)
    }

    /// An instruction whose result register a loop region defines natively, as a Number or as a
    /// tagged value.
    pub const fn defines_loop_result(self) -> bool {
        self.allocates() || self.traits().has(Traits::DEFINES_LOOP_RESULT)
    }

    /// An instruction a loop region may lower to native code; any other leaves at its exact PC.
    /// A conditional jump on two values is further bounded by its operator
    /// (`osr_loop::lowered_natively`).
    pub const fn lowers_in_loop(self) -> bool {
        self.defines_loop_result()
            || self.is_truthiness_jump()
            || self.traits().has(Traits::LOWERS_IN_LOOP)
    }

    /// An instruction whose result may hold any boxed value: an allocation, a copy, or a read of
    /// a capture, a field, an element, an environment local or a global.
    pub const fn carries_boxed_value(self) -> bool {
        self.allocates() || self.traits().has(Traits::CARRIES_BOXED_VALUE)
    }

    /// An instruction whose register and operand fields a loop region reads as values, the
    /// receiver of an indexed access aside (`WideInstruction::value_registers`).
    pub const fn reads_values(self) -> bool {
        self.is_truthiness_jump()
            || self.is_binary_arithmetic()
            || self.traits().has(Traits::READS_VALUES)
    }
}

impl WideInstruction {
    /// The register `field` reads as a value: a register field, or an operand field naming a
    /// register; `None` for a constant operand and for any field that is not read.
    fn read_register(self, field: InstructionField) -> Option<Register> {
        let layout = self.op().field_layout(field);
        match field {
            InstructionField::B if layout.is_operand_field() => self.operand_b().register_index(),
            InstructionField::C if layout.is_operand_field() => self.operand_c().register_index(),
            InstructionField::A |
            InstructionField::B |
            InstructionField::C => layout.reads_register().then(|| Register::from_raw(self.field_value(field))),
        }
    }

    /// The registers a value-reading instruction (`Op::reads_values`) reads as values, in field
    /// order; an indexed access's receiver (field B) is a heap view, not a value.
    pub fn value_registers(self) -> impl Iterator<Item = Register> {
        let receiver = self.op().is_indexed_access();
        InstructionField::ALL
            .iter()
            .copied()
            .filter(move |field| !(receiver && *field == InstructionField::B))
            .filter_map(move |field| self.read_register(field))
    }
}

#[cfg(test)]
#[path = "admission/tests.rs"]
mod tests;
