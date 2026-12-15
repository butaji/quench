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

#[derive(Clone, Copy)]
#[repr(transparent)]
pub struct Instr(u64);

impl std::fmt::Debug for Instr {
    fn fmt(&self, output: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        output
            .debug_struct("Instr")
            .field("op", &self.op())
            .field("a", &self.a())
            .field("b", &self.b())
            .field("c", &self.c())
            .field("imm", &self.imm())
            .finish()
    }
}

const _: () = assert!(std::mem::size_of::<Instr>() == 8);
const _: () = assert!(Op::COUNT <= 1 << Instr::OP_BITS);

impl Instr {
    // Keep the packed instruction at 64 bits while allowing the opcode set to
    // grow. The explicit Wide form carries full-width operands when this
    // slightly smaller narrow immediate is insufficient.
    const OP_BITS: u32 = Op::COUNT.next_power_of_two().trailing_zeros();
    const FIELD_BITS: u32 = 14;
    const FIELD_MASK: u64 = (1 << Self::FIELD_BITS) - 1;
    const FIELD_TAG_BITS: u32 = 2;
    const FIELD_PAYLOAD_BITS: u32 = Self::FIELD_BITS - Self::FIELD_TAG_BITS;
    const FIELD_TAG_SHIFT: u32 = Self::FIELD_BITS - Self::FIELD_TAG_BITS;
    const FIELD_RESERVED_TAG_MASK: u16 = ((1 << Self::FIELD_TAG_BITS) - 1) << Self::FIELD_TAG_SHIFT;
    const FIELD_PAYLOAD_MASK: u16 = (1 << Self::FIELD_PAYLOAD_BITS) - 1;
    const FIELD_SOURCE_HIGH_SHIFT: u32 = Self::FIELD_BITS;
    /// The operand position of `c`: the opcode is position 0, then `a` and `b`.
    const C_POSITION: usize = 2;
    /// The wide form's field slot of the immediate, after `a`, `b` and `c`.
    const IMM_FIELD_SLOT: u32 = 3;
    const FIELD_PACKED_HIGH_SHIFT: u32 = Self::FIELD_PAYLOAD_BITS;
    const FIELD_SENTINEL: u16 = Self::FIELD_MASK as u16 - 1;
    const FIELD_SENTINEL_NEXT: u16 = Self::FIELD_SENTINEL + 1;
    const FIELD_SENTINEL_START: u16 = u16::MAX - 1;
    const A_SHIFT: u32 = Self::OP_BITS;
    const B_SHIFT: u32 = Self::A_SHIFT + Self::FIELD_BITS;
    const C_SHIFT: u32 = Self::B_SHIFT + Self::FIELD_BITS;
    const IMM_SHIFT: u32 = Self::C_SHIFT + Self::FIELD_BITS;
    const NARROW_IMMEDIATE_BITS: u32 = u64::BITS - Self::IMM_SHIFT;
    const NARROW_IMMEDIATE_MASK: u32 = (1 << Self::NARROW_IMMEDIATE_BITS) - 1;

    #[quench_macros::test_visible]
    #[inline(always)]
    pub fn new(op: Op, a: u16, b: u16, c: u16, imm: u32) -> Self {
        Self::try_new(op, a, b, c, imm).expect("instruction exceeds packed domain")
    }

    pub fn try_new(op: Op, a: u16, b: u16, c: u16, imm: u32) -> Option<Self> {
        let a = Self::pack_field(op, 0, a)?;
        let b = Self::pack_field(op, 1, b)?;
        let c = Self::pack_field(op, Self::C_POSITION, c)?;
        let imm = Self::pack_immediate(op, imm)?;
        Some(Self(
            op as u64
                | (u64::from(a) << Self::A_SHIFT)
                | (u64::from(b) << Self::B_SHIFT)
                | (u64::from(c) << Self::C_SHIFT)
                | (u64::from(imm) << Self::IMM_SHIFT),
        ))
    }

    pub fn wide(index: usize) -> Option<Self> {
        let index = u64::try_from(index).ok()?;
        let payload_bits = u64::BITS - Self::OP_BITS;
        let max = (1_u64 << payload_bits) - 1;
        (Op::Wide.is_wide_marker() && index <= max)
            .then_some(Self(Op::Wide as u64 | (index << Self::OP_BITS)))
    }

    pub(crate) fn wide_from_fields(a: u16, b: u16, c: u16, imm: u32) -> Option<Self> {
        if imm > Self::NARROW_IMMEDIATE_MASK {
            return None;
        }
        let index = u64::from(a)
            | (u64::from(b) << Self::FIELD_BITS)
            | (u64::from(c) << (Self::FIELD_BITS * Self::C_POSITION as u32))
            | (u64::from(imm) << (Self::FIELD_BITS * Self::IMM_FIELD_SLOT));
        Self::wide(usize::try_from(index).ok()?)
    }

    #[inline(always)]
    pub const fn is_wide(self) -> bool {
        self.op().is_wide_marker()
    }

    pub const fn wide_index(self) -> usize {
        debug_assert!(matches!(
            self.op().immediate_role(),
            ImmediateRole::WideInstructionIndex
        ));
        (self.0 >> Self::OP_BITS) as usize
    }

    #[inline(always)]
    pub const fn as_wide(self) -> WideInstruction {
        WideInstruction::new(self.op(), self.a(), self.b(), self.c(), self.imm())
    }

    #[inline]
    pub const fn op(self) -> Op {
        // SAFETY: construction and residual decoding reject IDs outside the
        // contiguous macro-generated opcode range.
        unsafe { std::mem::transmute::<u16, Op>((self.0 & ((1 << Self::OP_BITS) - 1)) as u16) }
    }

    #[quench_macros::test_visible]
    #[inline]
    pub(crate) const fn a(self) -> u16 {
        if self.is_wide() {
            return ((self.0 >> Self::A_SHIFT) & Self::FIELD_MASK) as u16;
        }
        Self::unpack_field(self.op(), 0, (self.0 >> Self::A_SHIFT) as u16)
    }

    #[quench_macros::test_visible]
    #[inline]
    pub(crate) const fn b(self) -> u16 {
        if self.is_wide() {
            return ((self.0 >> Self::B_SHIFT) & Self::FIELD_MASK) as u16;
        }
        Self::unpack_field(self.op(), 1, (self.0 >> Self::B_SHIFT) as u16)
    }

    #[quench_macros::test_visible]
    #[inline]
    pub(crate) const fn c(self) -> u16 {
        if self.is_wide() {
            return ((self.0 >> Self::C_SHIFT) & Self::FIELD_MASK) as u16;
        }
        Self::unpack_field(self.op(), Self::C_POSITION, (self.0 >> Self::C_SHIFT) as u16)
    }

    #[inline]
    pub(crate) const fn imm(self) -> u32 {
        if self.is_wide() {
            return (self.0 >> Self::IMM_SHIFT) as u32;
        }
        Self::unpack_immediate(self.op(), (self.0 >> Self::IMM_SHIFT) as u16)
    }

    pub(crate) fn set_op(&mut self, value: Op) {
        if self.is_wide() {
            assert_eq!(value, self.op(), "wide instruction reference is immutable");
            return;
        }
        *self = Self::new(value, self.a(), self.b(), self.c(), self.imm());
    }

    pub(crate) fn set_a(&mut self, value: u16) {
        *self = Self::new(self.op(), value, self.b(), self.c(), self.imm());
    }

    pub(crate) fn set_returns_from_frame(&mut self) {
        debug_assert!(self.op().result_layout().allows_return());
        self.set_a(self.a() | RETURN_REGISTER);
    }

    pub(crate) fn set_this_result(&mut self) {
        debug_assert!(self.op().result_layout().allows_this_write());
        self.set_a(self.a() | SET_THIS_REGISTER);
    }

    pub(crate) fn set_b(&mut self, value: u16) {
        *self = Self::new(self.op(), self.a(), value, self.c(), self.imm());
    }

    /// `set_b`, or `None` with the instruction unchanged when `value` does not fit B.
    pub(crate) fn try_set_b(&mut self, value: u16) -> Option<()> {
        *self = Self::try_new(self.op(), self.a(), value, self.c(), self.imm())?;
        Some(())
    }

    /// `set_c`, or `None` with the instruction unchanged when `value` does not fit C.
    pub(crate) fn try_set_c(&mut self, value: u16) -> Option<()> {
        *self = Self::try_new(self.op(), self.a(), self.b(), value, self.imm())?;
        Some(())
    }

    pub(crate) fn set_c(&mut self, value: u16) {
        *self = Self::new(self.op(), self.a(), self.b(), value, self.imm());
    }

    pub(crate) fn set_imm(&mut self, value: u32) {
        *self = Self::new(self.op(), self.a(), self.b(), self.c(), value);
    }

    pub(crate) fn try_set_jump_target(&mut self, target: u32) -> bool {
        debug_assert_eq!(self.op().immediate_role(), ImmediateRole::JumpTarget);
        let Some(patched) = Self::try_new(self.op(), self.a(), self.b(), self.c(), target) else {
            return false;
        };
        *self = patched;
        true
    }

    const fn pack_field(op: Op, position: usize, value: u16) -> Option<u16> {
        if position == 1
            && matches!(op.field_layout(InstructionField::B), FieldLayout::FieldBase)
            && value >= Self::FIELD_SENTINEL_START
        {
            return Some(if value == u16::MAX {
                Self::FIELD_SENTINEL_NEXT
            } else {
                Self::FIELD_SENTINEL
            });
        }
        if value & Self::FIELD_RESERVED_TAG_MASK != 0 {
            return None;
        }
        Some(
            (value & Self::FIELD_PAYLOAD_MASK)
                | ((value >> Self::FIELD_SOURCE_HIGH_SHIFT) << Self::FIELD_PACKED_HIGH_SHIFT),
        )
    }

    #[inline(always)]
    const fn unpack_field(op: Op, position: usize, packed: u16) -> u16 {
        let packed = packed & Self::FIELD_MASK as u16;
        if position == 1
            && matches!(op.field_layout(InstructionField::B), FieldLayout::FieldBase)
            && packed >= Self::FIELD_SENTINEL
        {
            return if packed == Self::FIELD_SENTINEL {
                Self::FIELD_SENTINEL_START
            } else {
                u16::MAX
            };
        }
        Self::unpack_plain_field(packed)
    }

    #[inline(always)]
    const fn unpack_plain_field(packed: u16) -> u16 {
        let packed = packed & Self::FIELD_MASK as u16;
        (packed & Self::FIELD_PAYLOAD_MASK)
            | ((packed >> Self::FIELD_PACKED_HIGH_SHIFT) << Self::FIELD_SOURCE_HIGH_SHIFT)
    }

    const fn pack_immediate(op: Op, value: u32) -> Option<u16> {
        if op.immediate_layout().uses_packed_pair() {
            let high = value >> PACKED_PAIR_SOURCE_SHIFT;
            let low = value & PACKED_PAIR_SOURCE_MASK;
            if high > PACKED_PAIR_HIGH_MASK || low > PACKED_PAIR_LOW_MASK {
                return None;
            }
            Some(((high as u16) << PACKED_PAIR_LOW_BITS) | low as u16)
        } else if value <= Self::NARROW_IMMEDIATE_MASK {
            Some(value as u16)
        } else {
            None
        }
    }

    #[inline(always)]
    const fn unpack_immediate(op: Op, packed: u16) -> u32 {
        if op.immediate_layout().uses_packed_pair() {
            (((packed >> PACKED_PAIR_LOW_BITS) as u32) << PACKED_PAIR_SOURCE_SHIFT)
                | ((packed as u32) & PACKED_PAIR_LOW_MASK)
        } else {
            packed as u32
        }
    }
}

layout_accessors!(Instr);

mod operands;
#[cfg(test)]
mod tests;
