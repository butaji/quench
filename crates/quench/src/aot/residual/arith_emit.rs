//! The numeric operators of a residual function (`emit`): each in the narrowest rank whose
//! result holds every value of its operands' kinds (`ops::arith`).
use super::emit::{Emitter, Held};
use super::kinds::{RANK_INT32, RANK_INT53, RANK_NUMBER};
use super::ops::{is_op, Arith};
use oxc_ast::ast::BinaryOperator as B;
use quench_runtime::cranelift_codegen::ir::{self, types, InstBuilder};

impl Emitter<'_, '_> {
    /// The code of a numeric binary operator, by the arithmetic `ops::arith` chose for it.
    pub(super) fn arith(&mut self, arith: Arith, left: (ir::Value, u8), right: (ir::Value, u8)) -> Held {
        match arith {
            Arith::Bitwise(operator) => self.bitwise(operator, left, right),
            Arith::UnsignedShiftNarrow | Arith::UnsignedShift => self.unsigned_shift(arith, left, right),
            Arith::Integer(operator, _) => self.integer(operator, left, right),
            Arith::Float(operator) => self.float(operator, left, right),
        }
    }

    /// A bitwise operator on int32s.
    fn bitwise(&mut self, operator: u32, (a, ra): (ir::Value, u8), (c, rc): (ir::Value, u8)) -> Held {
        let (a, c) = (self.int32(a, ra), self.int32(c, rc));
        let ins = self.b.ins();
        Held::Number(match () {
            _ if is_op(operator, B::ShiftLeft) => ins.ishl(a, c),
            _ if is_op(operator, B::ShiftRight) => ins.sshr(a, c),
            _ if is_op(operator, B::BitwiseOR) => ins.bor(a, c),
            _ if is_op(operator, B::BitwiseXOR) => ins.bxor(a, c),
            _ => ins.band(a, c),
        }, RANK_INT32)
    }

    /// `>>>`: a narrow count keeps an int32, any other count leaves an unsigned 32-bit Number.
    fn unsigned_shift(&mut self, arith: Arith, (a, ra): (ir::Value, u8), (c, rc): (ir::Value, u8)) -> Held {
        let (a, c) = (self.int32(a, ra), self.int32(c, rc));
        let shifted = self.b.ins().ushr(a, c);
        if matches!(arith, Arith::UnsignedShiftNarrow) {
            return Held::Number(shifted, RANK_INT32);
        }
        let wide = self.b.ins().uextend(types::I64, shifted);
        Held::Number(self.b.ins().fcvt_from_sint(types::F64, wide), RANK_NUMBER)
    }

    /// An integer sum, difference or product on int64s (`ops::integer_bits` keeps it exact).
    fn integer(&mut self, operator: u32, (a, ra): (ir::Value, u8), (c, rc): (ir::Value, u8)) -> Held {
        let (a, c) = (self.widen(a, ra, RANK_INT53), self.widen(c, rc, RANK_INT53));
        let ins = self.b.ins();
        let sum = match () {
            _ if is_op(operator, B::Addition) => ins.iadd(a, c),
            _ if is_op(operator, B::Subtraction) => ins.isub(a, c),
            _ => ins.imul(a, c),
        };
        Held::Number(sum, RANK_INT53)
    }

    /// A binary64 arithmetic operator.
    fn float(&mut self, operator: u32, (a, ra): (ir::Value, u8), (c, rc): (ir::Value, u8)) -> Held {
        let (a, c) = (self.widen(a, ra, RANK_NUMBER), self.widen(c, rc, RANK_NUMBER));
        let ins = self.b.ins();
        Held::Number(match () {
            _ if is_op(operator, B::Addition) => ins.fadd(a, c),
            _ if is_op(operator, B::Subtraction) => ins.fsub(a, c),
            _ if is_op(operator, B::Multiplication) => ins.fmul(a, c),
            _ => ins.fdiv(a, c),
        }, RANK_NUMBER)
    }
}
