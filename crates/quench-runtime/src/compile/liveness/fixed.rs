//! The transfers of the ops whose field layout alone decides them (`FixedTransfer`), tabled per op
//! (`FIXED_TRANSFERS`); the general derivation in `liveness` covers the rest.
use super::*;

/// The transfer of an op whose field layout alone decides it: each of A, B and C a register
/// it reads, writes or both, or a field naming no register; no register window or pair,
/// operand, field base, optional register, numeric local target, method site or
/// superinstruction (`uses`, `definitions`). Most instructions are of such ops.
#[derive(Clone, Copy)]
pub(super) struct FixedTransfer {
    /// The fields, in `InstructionField::ALL` order, whose register the op reads.
    reads: [bool; 3],
    /// The fields, in that order, whose register the op writes.
    writes: [bool; 3],
    reads_result: bool,
    has_result: bool,
}

/// Whether `op`'s immediate is a packed operand pair or window, or an indexed one whose reads
/// are not fixed.
const fn has_packed_or_indexed_immediate(op: Op) -> bool {
    op.immediate_layout().packs_registers()
        || matches!(
            op.immediate_role(),
            ImmediateRole::MethodSiteIndex | ImmediateRole::SuperinstructionIndex
        )
}

impl FixedTransfer {
    /// `op`'s fixed transfer, when its layout decides one.
    const fn of(op: Op) -> Option<Self> {
        if has_packed_or_indexed_immediate(op) {
            return None;
        }
        let mut reads = [false; 3];
        let mut writes = [false; 3];
        let mut index = 0;
        while index < InstructionField::ALL.len() {
            let layout = op.field_layout(InstructionField::ALL[index]);
            match layout {
                FieldLayout::RegisterWindowBase
                | FieldLayout::Operand
                | FieldLayout::NumericIndexOperand
                | FieldLayout::FieldBase
                | FieldLayout::OptionalRegister
                | FieldLayout::OptionalReadRegister
                | FieldLayout::ConstructArguments
                | FieldLayout::NumericLocalTarget => return None,
                _ => {}
            }
            reads[index] = layout.reads_register();
            writes[index] = layout.writes_register();
            index += 1;
        }
        Some(Self {
            reads,
            writes,
            reads_result: op.result_layout().reads_result_register(),
            has_result: op.has_result_register(),
        })
    }

    /// The registers of `instruction`'s fields that `flags` marks.
    #[inline(always)]
    fn registers(instruction: WideInstruction, flags: [bool; 3]) -> RegisterSet {
        let mut set = RegisterSet::default();
        let mut index = 0;
        while index < flags.len() {
            if flags[index] {
                set |= register_bit(instruction.field_value(InstructionField::ALL[index]));
            }
            index += 1;
        }
        set
    }

    #[inline(always)]
    pub(super) fn uses(self, instruction: WideInstruction) -> RegisterSet {
        let result = if self.reads_result {
            register_bit(instruction.result_register())
        } else {
            RegisterSet::default()
        };
        Self::registers(instruction, self.reads) | result
    }

    #[inline(always)]
    pub(super) fn definitions(self, instruction: WideInstruction) -> RegisterSet {
        let result = if self.has_result
            && !instruction.returns_from_frame()
            && !instruction.writes_numeric_local()
        {
            register_bit(instruction.result_register())
        } else {
            RegisterSet::default()
        };
        Self::registers(instruction, self.writes) | result
    }
}

/// `FixedTransfer::of` of every op, by op.
pub(super) const FIXED_TRANSFERS: [Option<FixedTransfer>; Op::COUNT] = {
    let mut table = [None; Op::COUNT];
    let mut index = 0;
    while index < Op::COUNT {
        if let Some(op) = Op::from_index(index) {
            table[index] = FixedTransfer::of(op);
        }
        index += 1;
    }
    table
};
