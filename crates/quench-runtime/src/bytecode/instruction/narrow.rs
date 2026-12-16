//! The narrow form of an instruction: one packed 64-bit word, with its operand fields and
//! immediate packed into it. A wide instruction (`WideInstruction`) is its decoded twin.

use super::*;

#[derive(Clone, Copy)]
#[repr(transparent)]
pub struct Instr(pub(super) u64);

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
    pub(super) const OP_BITS: u32 = Op::COUNT.next_power_of_two().trailing_zeros();
    pub(super) const FIELD_BITS: u32 = 14;
    const FIELD_MASK: u64 = (1 << Self::FIELD_BITS) - 1;
    const FIELD_TAG_BITS: u32 = 2;
    const FIELD_PAYLOAD_BITS: u32 = Self::FIELD_BITS - Self::FIELD_TAG_BITS;
    const FIELD_TAG_SHIFT: u32 = Self::FIELD_BITS - Self::FIELD_TAG_BITS;
    pub(super) const FIELD_RESERVED_TAG_MASK: u16 =
        ((1 << Self::FIELD_TAG_BITS) - 1) << Self::FIELD_TAG_SHIFT;
    pub(super) const FIELD_PAYLOAD_MASK: u16 = (1 << Self::FIELD_PAYLOAD_BITS) - 1;
    const FIELD_SOURCE_HIGH_SHIFT: u32 = Self::FIELD_BITS;
    /// The operand position of `c`: the opcode is position 0, then `a` and `b`.
    const C_POSITION: usize = 2;
    /// The wide form's field slot of the immediate, after `a`, `b` and `c`.
    const IMM_FIELD_SLOT: u32 = 3;
    const FIELD_PACKED_HIGH_SHIFT: u32 = Self::FIELD_PAYLOAD_BITS;
    const FIELD_SENTINEL: u16 = Self::FIELD_MASK as u16 - 1;
    const FIELD_SENTINEL_NEXT: u16 = Self::FIELD_SENTINEL + 1;
    pub(super) const FIELD_SENTINEL_START: u16 = u16::MAX - 1;
    const A_SHIFT: u32 = Self::OP_BITS;
    const B_SHIFT: u32 = Self::A_SHIFT + Self::FIELD_BITS;
    const C_SHIFT: u32 = Self::B_SHIFT + Self::FIELD_BITS;
    const IMM_SHIFT: u32 = Self::C_SHIFT + Self::FIELD_BITS;
    pub(super) const NARROW_IMMEDIATE_BITS: u32 = u64::BITS - Self::IMM_SHIFT;
    pub(super) const NARROW_IMMEDIATE_MASK: u32 = (1 << Self::NARROW_IMMEDIATE_BITS) - 1;

    #[quench_macros::test_visible]
    #[cfg_attr(not(quench_unoptimized), inline(always))]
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

    #[cfg_attr(not(quench_unoptimized), inline(always))]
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

    #[cfg_attr(not(quench_unoptimized), inline(always))]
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
        Self::unpack_field(
            self.op(),
            Self::C_POSITION,
            (self.0 >> Self::C_SHIFT) as u16,
        )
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

    #[cfg_attr(not(quench_unoptimized), inline(always))]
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

    #[cfg_attr(not(quench_unoptimized), inline(always))]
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

    #[cfg_attr(not(quench_unoptimized), inline(always))]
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
