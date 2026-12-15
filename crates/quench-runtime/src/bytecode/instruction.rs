use super::{
    Atom, ConstructArguments, Effects, FieldBase, FieldLayout, FieldLookup, ImmediateLayout,
    ImmediateRole, InstructionField, Op, Operand, REGISTER_MASK, RETURN_REGISTER, Register,
    RegisterWindow, ResultLayout, SET_THIS_REGISTER, Traits,
};

#[macro_use]
mod layout_result_accessors;
#[macro_use]
mod layout_operand_accessors;
#[macro_use]
mod layout_accessors;

const PACKED_PAIR_LOW_BITS: u32 = 8;
const PACKED_PAIR_HIGH_BITS: u32 = Instr::NARROW_IMMEDIATE_BITS - PACKED_PAIR_LOW_BITS;
const PACKED_PAIR_SOURCE_SHIFT: u32 = u16::BITS;
const PACKED_PAIR_SOURCE_MASK: u32 = u16::MAX as u32;
const PACKED_PAIR_LOW_MASK: u32 = (1 << PACKED_PAIR_LOW_BITS) - 1;
const PACKED_PAIR_HIGH_MASK: u32 = (1 << PACKED_PAIR_HIGH_BITS) - 1;

/// The width of an operand field in the two-word form of a `WideInstruction` (`words`): the opcode and
/// the three operands each take one field of the first word.
const WORD_FIELD_BITS: u32 = u16::BITS;
const WORD_FIELD_MASK: u64 = u16::MAX as u64;
/// The index of each operand field in the two-word form (the opcode is field 0).
const WORD_FIELD_A: u32 = 1;
const WORD_FIELD_B: u32 = 2;
const WORD_FIELD_C: u32 = 3;

/// The registers an instruction writes (`written_registers`), read off the instruction at once: each field's
/// register and a `yield*` pair (`single`), then a register fill's window. Plain data, so a caller's loop over it
/// compiles to straight-line reads, not a chain of adapters.
pub struct WrittenRegisters {
    single: [Option<Register>; WrittenRegisters::SINGLE],
    next: usize,
    fill: core::ops::Range<u16>,
}

impl WrittenRegisters {
    /// One register per instruction field, then the two of a register pair.
    const SINGLE: usize = InstructionField::ALL.len() + 2;
}

impl Iterator for WrittenRegisters {
    type Item = Register;

    #[inline]
    fn next(&mut self) -> Option<Register> {
        while self.next < Self::SINGLE {
            let register = self.single[self.next];
            self.next += 1;
            if register.is_some() {
                return register;
            }
        }
        self.fill.next().map(Register::from_raw)
    }
}

/// The raw register numbers `base` and the `len` after it, as a range. Saturates at the top of the register file.
fn register_run(base: u16, len: u16) -> core::ops::Range<u16> {
    base..base.saturating_add(len)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WideInstruction {
    op: Op,
    a: u16,
    b: u16,
    c: u16,
    imm: u32,
}

impl WideInstruction {
    /// Whether this is a `Return` of no values (`RETURN_NO_VALUES`).
    #[inline]
    pub fn returns_no_values(self) -> bool {
        self.op().is_return() && self.b() == super::RETURN_NO_VALUES
    }

    /// The local slot a field lookup reads its base from (`FieldBase::local`). Only
    /// field-lookup instructions carry a `FieldBase` in `b`; elsewhere `b` may be an
    /// operand whose tag bits overlap the local flag.
    pub(crate) fn local_field_base(self) -> Option<u16> {
        if self.op().immediate_role() != ImmediateRole::FieldLookup {
            return None;
        }
        match self.field_lookup()? {
            super::FieldLookup::Atom { base, .. } => base.local_index(),
            super::FieldLookup::Site(_) => None,
        }
    }

    #[inline]
    pub const fn new(op: Op, a: u16, b: u16, c: u16, imm: u32) -> Self {
        Self { op, a, b, c, imm }
    }

    /// Every field of the instruction as two words, equal exactly where the instructions are
    /// (`lane_facts::plan_key`).
    #[inline]
    pub const fn words(self) -> (u64, u32) {
        (
            (self.op as u16 as u64)
                | (self.a as u64) << (WORD_FIELD_A * WORD_FIELD_BITS)
                | (self.b as u64) << (WORD_FIELD_B * WORD_FIELD_BITS)
                | (self.c as u64) << (WORD_FIELD_C * WORD_FIELD_BITS),
            self.imm,
        )
    }

    /// The inverse of `words`: the instruction the two words name, `None` where the first holds no opcode.
    #[inline]
    pub fn from_words(first: u64, imm: u32) -> Option<Self> {
        let op = Op::from_index((first & WORD_FIELD_MASK) as usize)?;
        let field = |index: u32| (first >> (index * WORD_FIELD_BITS)) as u16;
        Some(Self::new(
            op,
            field(WORD_FIELD_A),
            field(WORD_FIELD_B),
            field(WORD_FIELD_C),
            imm,
        ))
    }

    #[inline]
    pub const fn op(self) -> Op {
        self.op
    }

    #[inline]
    pub const fn a(self) -> u16 {
        self.a
    }

    #[inline]
    pub const fn b(self) -> u16 {
        self.b
    }

    #[inline]
    pub const fn c(self) -> u16 {
        self.c
    }

    #[inline]
    pub const fn imm(self) -> u32 {
        self.imm
    }

    /// The instruction with its immediate replaced by `imm`, as a set of programs renumbers an atom.
    #[inline]
    pub const fn with_imm(self, imm: u32) -> Self {
        Self { imm, ..self }
    }

    pub(crate) fn set_op(&mut self, op: Op) {
        self.op = op;
    }

    /// Retargets the A field, which a result-register op writes.
    #[inline]
    pub(crate) fn set_a(&mut self, value: u16) {
        self.a = value;
    }

    #[inline]
    pub(crate) fn set_b(&mut self, value: u16) {
        self.b = value;
    }

    #[inline]
    pub(crate) fn set_c(&mut self, value: u16) {
        self.c = value;
    }

    /// Wide fields hold any `u16`, so these always succeed.
    #[inline]
    pub(crate) fn try_set_b(&mut self, value: u16) -> Option<()> {
        self.b = value;
        Some(())
    }

    #[inline]
    pub(crate) fn try_set_c(&mut self, value: u16) -> Option<()> {
        self.c = value;
        Some(())
    }

    pub(crate) fn set_imm(&mut self, imm: u32) {
        self.imm = imm;
    }

    pub(crate) fn set_returns_from_frame(&mut self) {
        debug_assert!(self.op().result_layout().allows_return());
        self.a |= RETURN_REGISTER;
    }

    /// The instruction without its return flag where that is its only result flag (it completes its
    /// function with the value it would write to its result register, and does nothing else with it),
    /// and whether it had it; any other instruction as it is.
    pub fn split_return(self) -> (Self, bool) {
        let returning = self.result_flags() == RETURN_REGISTER && self.returns_from_frame();
        (
            if returning {
                self.without_return()
            } else {
                self
            },
            returning,
        )
    }

    /// The instruction without its return flag: the same operation, which writes its result register.
    pub const fn without_return(mut self) -> Self {
        self.a &= !RETURN_REGISTER;
        self
    }
}

layout_accessors!(WideInstruction);


mod narrow;
pub use narrow::Instr;

mod operands;
#[cfg(test)]
mod tests;
