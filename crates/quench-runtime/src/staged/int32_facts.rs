//! The int32 facts one abstract solve (`abstract_flow`) proved: which registers hold an int32
//! before each instruction, as bits, and which instructions a path reaches. The solve records
//! them as it runs each row, so no frame per instruction is kept.

use super::abstract_frame::AbstractFrame;
use crate::bitset::BitSet;
use crate::typed_ir::Type;

/// The largest magnitude an integer may have and still sum exactly, in binary64, with another such integer: both within
/// 2^52 keeps their sum within 2^53.
const EXACT_SUM_BOUND: i64 = 1 << 52;

/// Whether `ty` is an integer type whose members all sum exactly with any other such member (`EXACT_SUM_BOUND`): an
/// int32 is one, and so is a wider integer range within the bound.
pub fn sums_exactly(ty: Type) -> bool {
    ty.int_range()
        .is_some_and(|range| range.min >= -EXACT_SUM_BOUND && range.max <= EXACT_SUM_BOUND)
}

/// Which registers a solve proved an int32 before each instruction (`Type::INT32`, a defined
/// register), which hold an integer that sums exactly (`sums_exactly`), one row of bits per
/// instruction each, and which instructions a path reaches.
#[derive(Clone)]
pub struct Int32Facts {
    registers: usize,
    reached: BitSet,
    int32: BitSet,
    exact: BitSet,
}

impl Int32Facts {
    pub(super) fn new(instructions: usize, registers: usize) -> Self {
        Self {
            registers,
            reached: BitSet::new(instructions),
            int32: BitSet::new(instructions * registers),
            exact: BitSet::new(instructions * registers),
        }
    }

    /// Records `frame` as the frame before the instruction at `pc`, over what an earlier
    /// transfer of its block recorded.
    pub(super) fn record(&mut self, pc: usize, frame: &AbstractFrame) {
        self.reached.insert(pc);
        let row = pc * self.registers;
        for (register, slot) in frame.slots.iter().take(self.registers).enumerate() {
            if slot.ty != Type::NEVER
                && slot.ty.is_subtype(Type::INT32)
            {
                self.int32.insert(row + register);
            } else {
                self.int32.remove(row + register);
            }
            if sums_exactly(slot.ty) {
                self.exact.insert(row + register);
            } else {
                self.exact.remove(row + register);
            }
        }
    }

    /// Whether a path reaches the instruction at `pc`.
    pub fn reaches(&self, pc: usize) -> bool {
        self.reached.contains(pc)
    }

    /// Whether `register` holds, before the instruction at `pc`, an integer that sums exactly with
    /// any other `sums_exactly` integer: false where no path reaches `pc`.
    pub fn exact_integer(&self, pc: usize, register: usize) -> bool {
        register < self.registers
            && self.reaches(pc)
            && self.exact.contains(pc * self.registers + register)
    }

    /// Whether `register` holds an int32 before the instruction at `pc`: false where no path
    /// reaches `pc` or none defined the register.
    pub fn holds(&self, pc: usize, register: usize) -> bool {
        register < self.registers
            && self.reaches(pc)
            && self.int32.contains(pc * self.registers + register)
    }
}
