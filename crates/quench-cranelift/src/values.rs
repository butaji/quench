//! Value operations on slots: constants, arithmetic, comparisons, conversions and selection.
//! Integer and float forms are chosen by the slot; every operation is total on its slot.

use cranelift_codegen::ir::{
    self, InstBuilder, Value,
    condcodes::{FloatCC, IntCC},
    immediates::{Ieee32, Ieee64},
};
use quench_machine::{Binary, Compare, Slot, Unary};

use crate::slots::{is_float, is_integer};
use crate::{Clif, Sink};

/// Subtracted from a truncated quotient to round it toward negative infinity.
const NEG_ONE: i64 = -1;
/// The truth bit that a Bit's logical not flips.
const BIT_TRUE: i64 = 1;

/// The low `width` bits of `bits`; `width` is the bit width of a Cranelift type.
fn fit_bits(bits: u64, width: u32) -> u64 {
    bits & (u64::MAX >> (u64::BITS - width))
}

impl<S: Sink> Clif<'_, S> {
    /// Constant of `slot` with the given bit pattern, truncated to the slot's width.
    pub(crate) fn emit_constant(&mut self, slot: Slot, bits: u64) -> Value {
        let ty = self.ty(slot);
        let word = fit_bits(bits, ty.bits());
        match slot {
            Slot::Bit | Slot::I32 | Slot::I64 | Slot::Address | Slot::Tagged => {
                self.builder.ins().iconst(ty, word as i64)
            }
            Slot::F64 => self.builder.ins().f64const(Ieee64::with_bits(word)),
            Slot::F32 => self.builder.ins().f32const(Ieee32::with_bits(word as u32)),
        }
    }

    /// One-operand operation on a value of `slot`.
    pub(crate) fn emit_unary(&mut self, op: Unary, slot: Slot, a: Value) -> Value {
        if is_float(slot) {
            self.float_unary(op, a)
        } else {
            self.int_unary(op, slot, a)
        }
    }

    fn float_unary(&mut self, op: Unary, a: Value) -> Value {
        let ins = self.builder.ins();
        match op {
            Unary::Negate => ins.fneg(a),
            Unary::Abs => ins.fabs(a),
            Unary::Sqrt => ins.sqrt(a),
            Unary::Floor => ins.floor(a),
            Unary::Ceil => ins.ceil(a),
            Unary::Truncate => ins.trunc(a),
            Unary::Not | Unary::CountLeadingZeros | Unary::CountTrailingZeros | Unary::PopCount => {
                unreachable!("integer-only unary {op:?} on a float slot: the facts typed the Block")
            }
        }
    }

    fn int_unary(&mut self, op: Unary, slot: Slot, a: Value) -> Value {
        let ins = self.builder.ins();
        match op {
            Unary::Negate => ins.ineg(a),
            Unary::Not if slot == Slot::Bit => ins.bxor_imm_s(a, BIT_TRUE),
            Unary::Not => ins.bnot(a),
            Unary::Abs => ins.iabs(a),
            // Rounding of an integer is the integer itself.
            Unary::Sqrt | Unary::Floor | Unary::Ceil | Unary::Truncate => a,
            Unary::CountLeadingZeros => ins.clz(a),
            Unary::CountTrailingZeros => ins.ctz(a),
            Unary::PopCount => ins.popcnt(a),
        }
    }

    /// Two-operand operation on values of `slot`.
    pub(crate) fn emit_binary(&mut self, op: Binary, slot: Slot, a: Value, b: Value) -> Value {
        if is_float(slot) {
            self.float_binary(op, slot, a, b)
        } else {
            self.int_binary(op, slot, a, b)
        }
    }

    fn float_binary(&mut self, op: Binary, slot: Slot, a: Value, b: Value) -> Value {
        match op {
            Binary::Add => self.builder.ins().fadd(a, b),
            Binary::Subtract => self.builder.ins().fsub(a, b),
            Binary::Multiply => self.builder.ins().fmul(a, b),
            Binary::Divide => self.builder.ins().fdiv(a, b),
            Binary::FloorDivide => {
                let quotient = self.builder.ins().fdiv(a, b);
                self.builder.ins().floor(quotient)
            }
            Binary::Remainder => self.float_fmod(a, b),
            Binary::Modulo => self.float_modulo(slot, a, b),
            Binary::Minimum => self.builder.ins().fmin(a, b),
            Binary::Maximum => self.builder.ins().fmax(a, b),
            Binary::CopySign => self.builder.ins().fcopysign(a, b),
            Binary::And
            | Binary::Or
            | Binary::Xor
            | Binary::ShiftLeft
            | Binary::ShiftRightSigned
            | Binary::ShiftRightUnsigned
            | Binary::RotateLeft
            | Binary::RotateRight => {
                unreachable!("bitwise {op:?} on a float slot: the facts typed the Block")
            }
        }
    }

    fn int_binary(&mut self, op: Binary, slot: Slot, a: Value, b: Value) -> Value {
        match op {
            Binary::Add => self.builder.ins().iadd(a, b),
            Binary::Subtract => self.builder.ins().isub(a, b),
            Binary::Multiply => self.builder.ins().imul(a, b),
            Binary::Divide => self.builder.ins().sdiv(a, b),
            Binary::FloorDivide => self.int_floor_divide(a, b),
            Binary::Remainder => self.builder.ins().srem(a, b),
            Binary::Modulo => self.int_modulo(a, b),
            Binary::And => self.builder.ins().band(a, b),
            Binary::Or => self.builder.ins().bor(a, b),
            Binary::Xor => self.builder.ins().bxor(a, b),
            Binary::ShiftLeft => self.builder.ins().ishl(a, b),
            Binary::ShiftRightSigned => self.builder.ins().sshr(a, b),
            Binary::ShiftRightUnsigned => self.builder.ins().ushr(a, b),
            Binary::RotateLeft => self.builder.ins().rotl(a, b),
            Binary::RotateRight => self.builder.ins().rotr(a, b),
            Binary::Minimum => self.builder.ins().smin(a, b),
            Binary::Maximum => self.builder.ins().smax(a, b),
            Binary::CopySign => {
                unreachable!("CopySign on integer slot {slot:?}: the facts typed the Block")
            }
        }
    }

    /// Whether a truncated remainder `r` must move toward the divisor `b`: nonzero, and
    /// of the opposite sign to `b`. Yields a truth bit.
    fn int_needs_fix(&mut self, r: Value, b: Value) -> Value {
        let nonzero = self.builder.ins().icmp_imm_s(IntCC::NotEqual, r, 0);
        let differ = self.builder.ins().bxor(r, b);
        let negative = self
            .builder
            .ins()
            .icmp_imm_s(IntCC::SignedLessThan, differ, 0);
        self.builder.ins().band(nonzero, negative)
    }

    /// Lua floor division: truncated quotient, corrected toward negative infinity.
    fn int_floor_divide(&mut self, a: Value, b: Value) -> Value {
        let quotient = self.builder.ins().sdiv(a, b);
        let remainder = self.builder.ins().srem(a, b);
        let adjusted = self.builder.ins().iadd_imm_s(quotient, NEG_ONE);
        let fix = self.int_needs_fix(remainder, b);
        self.builder.ins().select(fix, adjusted, quotient)
    }

    /// Lua modulo: the remainder takes the divisor's sign.
    fn int_modulo(&mut self, a: Value, b: Value) -> Value {
        let remainder = self.builder.ins().srem(a, b);
        let adjusted = self.builder.ins().iadd(remainder, b);
        let fix = self.int_needs_fix(remainder, b);
        self.builder.ins().select(fix, adjusted, remainder)
    }

    /// C `fmod` as `a - trunc(a / b) * b`.
    fn float_fmod(&mut self, a: Value, b: Value) -> Value {
        let quotient = self.builder.ins().fdiv(a, b);
        let whole = self.builder.ins().trunc(quotient);
        let back = self.builder.ins().fmul(whole, b);
        self.builder.ins().fsub(a, back)
    }

    /// Lua float modulo: `fmod`, shifted by the divisor when its sign differs from the result.
    fn float_modulo(&mut self, slot: Slot, a: Value, b: Value) -> Value {
        let m = self.float_fmod(a, b);
        let zero = self.emit_constant(slot, 0);
        let nonzero = self.builder.ins().fcmp(FloatCC::NotEqual, m, zero);
        let m_negative = self.builder.ins().fcmp(FloatCC::LessThan, m, zero);
        let b_negative = self.builder.ins().fcmp(FloatCC::LessThan, b, zero);
        let differ = self.builder.ins().bxor(m_negative, b_negative);
        let fix = self.builder.ins().band(nonzero, differ);
        let adjusted = self.builder.ins().fadd(m, b);
        self.builder.ins().select(fix, adjusted, m)
    }

    /// Comparison of two values of `slot`; yields a Bit.
    pub(crate) fn emit_compare(&mut self, op: Compare, slot: Slot, a: Value, b: Value) -> Value {
        if is_float(slot) {
            self.float_compare(op, a, b)
        } else {
            self.int_compare(op, a, b)
        }
    }

    fn int_compare(&mut self, op: Compare, a: Value, b: Value) -> Value {
        let cond = match op {
            Compare::Equal => IntCC::Equal,
            Compare::NotEqual => IntCC::NotEqual,
            Compare::Less => IntCC::SignedLessThan,
            Compare::LessOrEqual => IntCC::SignedLessThanOrEqual,
            Compare::Greater => IntCC::SignedGreaterThan,
            Compare::GreaterOrEqual => IntCC::SignedGreaterThanOrEqual,
            Compare::LessUnsigned => IntCC::UnsignedLessThan,
            Compare::LessOrEqualUnsigned => IntCC::UnsignedLessThanOrEqual,
            Compare::GreaterUnsigned => IntCC::UnsignedGreaterThan,
            Compare::GreaterOrEqualUnsigned => IntCC::UnsignedGreaterThanOrEqual,
        };
        self.builder.ins().icmp(cond, a, b)
    }

    fn float_compare(&mut self, op: Compare, a: Value, b: Value) -> Value {
        let cond = match op {
            Compare::Equal => FloatCC::Equal,
            Compare::NotEqual => FloatCC::NotEqual,
            Compare::Less => FloatCC::LessThan,
            Compare::LessOrEqual => FloatCC::LessThanOrEqual,
            Compare::Greater => FloatCC::GreaterThan,
            Compare::GreaterOrEqual => FloatCC::GreaterThanOrEqual,
            Compare::LessUnsigned
            | Compare::LessOrEqualUnsigned
            | Compare::GreaterUnsigned
            | Compare::GreaterOrEqualUnsigned => {
                unreachable!("unsigned order on a float slot: the facts typed the Block")
            }
        };
        self.builder.ins().fcmp(cond, a, b)
    }

    /// Change of representation from `from` to `to`; the facts proved the value fits.
    pub(crate) fn emit_convert(&mut self, from: Slot, to: Slot, a: Value) -> Value {
        if from == to {
            return a;
        }
        match (is_integer(from), is_integer(to)) {
            (true, true) => self.int_convert(from, to, a),
            (true, false) => self.int_to_float(from, to, a),
            (false, true) => self.float_to_int(from, to, a),
            (false, false) => self.float_convert(from, to, a),
        }
    }

    fn int_convert(&mut self, from: Slot, to: Slot, a: Value) -> Value {
        let (src, dst) = (self.ty(from), self.ty(to));
        if src == dst {
            a
        } else if dst.bits() < src.bits() {
            self.builder.ins().ireduce(dst, a)
        } else if matches!(from, Slot::Bit | Slot::Address) {
            self.builder.ins().uextend(dst, a)
        } else {
            self.builder.ins().sextend(dst, a)
        }
    }

    /// Tagged words reinterpret as F64 bits; every other integer converts by value.
    fn int_to_float(&mut self, from: Slot, to: Slot, a: Value) -> Value {
        if from == Slot::Tagged && to == Slot::F64 {
            self.reinterpret(to, a)
        } else {
            let ty = self.ty(to);
            self.builder.ins().fcvt_from_sint(ty, a)
        }
    }

    /// F64 bits reinterpret as a Tagged word; every other float converts by saturation.
    fn float_to_int(&mut self, from: Slot, to: Slot, a: Value) -> Value {
        if from == Slot::F64 && to == Slot::Tagged {
            self.reinterpret(to, a)
        } else {
            let ty = self.ty(to);
            self.builder.ins().fcvt_to_sint_sat(ty, a)
        }
    }

    fn float_convert(&mut self, from: Slot, to: Slot, a: Value) -> Value {
        let ty = self.ty(to);
        if from == Slot::F32 {
            self.builder.ins().fpromote(ty, a)
        } else {
            self.builder.ins().fdemote(ty, a)
        }
    }

    /// Same bits, the Cranelift type of `to`.
    fn reinterpret(&mut self, to: Slot, a: Value) -> Value {
        let ty = self.ty(to);
        self.builder.ins().bitcast(ty, ir::MemFlagsData::new(), a)
    }

    /// `cond ? a : b`; the result type follows `a` and `b`.
    pub(crate) fn emit_select(&mut self, _slot: Slot, cond: Value, a: Value, b: Value) -> Value {
        self.builder.ins().select(cond, a, b)
    }
}
