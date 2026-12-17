//! Inline arithmetic and comparisons on words. When both operands are small integers, or both are
//! raw doubles, the operation runs on the unboxed values and is boxed inline. A result the inline
//! path does not cover (an integer past the 48-bit payload, a NaN, an unordered comparison, `eq` on
//! doubles) and every other operand take the row, which defines the semantics. The inline path
//! never faults, so it adds no fault branch.

use cranelift_codegen::ir::{BlockArg, InstBuilder, MemFlagsData, Value, condcodes::{FloatCC, IntCC}, types};

use super::emit::Body;
use crate::heap::TRUE_SYM;
use crate::heap::FALSE_SYM;
use crate::repr::word::{Boxed, PAYLOAD_BITS, PAYLOAD_MASK, TAG_PREFIX, TAG_SHIFT};
use crate::term::Sym;

/// The bits an integer word fixes: the tag prefix and the tag's two high bits (zero for the two
/// integer tags, which both decode as integers).
const INT_MASK: u64 = TAG_PREFIX | (0b110 << TAG_SHIFT);
/// The operands of a binary row.
pub const BINARY_ARITY: usize = 2;
/// The left shift that puts a 48-bit payload at the top; an arithmetic shift back sign-extends it.
const EXTEND_SHIFT: i64 = (u64::BITS - PAYLOAD_BITS) as i64;

/// The binary rows with an inline path.
#[derive(Clone, Copy)]
pub enum Binary {
    Add,
    Sub,
    Mul,
    Lt,
    Le,
    Eq,
}

impl Binary {
    /// The operator a row name is, when it has an inline path.
    #[must_use]
    pub fn of(name: &str) -> Option<Self> {
        Some(match name {
            "+" => Self::Add,
            "-" => Self::Sub,
            "*" => Self::Mul,
            "<" => Self::Lt,
            "<=" => Self::Le,
            "eq" => Self::Eq,
            _ => return None,
        })
    }

    fn compares(self) -> bool {
        matches!(self, Self::Lt | Self::Le | Self::Eq)
    }
}

impl Body<'_, '_, '_> {
    /// `op x y`, the row `s` on words: inline when both are integers or both doubles.
    pub fn binary(&mut self, s: Sym, op: Binary, x: Value, y: Value) -> Value {
        let join = self.fb.create_block();
        self.fb.append_block_param(join, types::I64);
        let slow = self.fb.create_block();
        let (int_path, not_int, f_path) = (self.fb.create_block(), self.fb.create_block(), self.fb.create_block());
        let both_int = self.both_tagged(x, y, INT_MASK, TAG_PREFIX, IntCC::Equal);
        self.fb.ins().brif(both_int, int_path, &[], not_int, &[]);
        self.fb.switch_to_block(int_path);
        self.int_path(op, x, y, join, slow);
        self.fb.switch_to_block(not_int);
        let both_double = self.both_tagged(x, y, TAG_PREFIX, TAG_PREFIX, IntCC::NotEqual);
        self.fb.ins().brif(both_double, f_path, &[], slow, &[]);
        self.fb.switch_to_block(f_path);
        self.f64_path(op, x, y, join, slow);
        self.fb.switch_to_block(slow);
        let v = self.row_value(s, &[x, y]);
        self.fb.ins().jump(join, &[BlockArg::Value(v)]);
        self.fb.switch_to_block(join);
        self.fb.block_params(join)[0]
    }

    /// Whether both words, masked by `mask`, compare with `cond` to `want`.
    fn both_tagged(&mut self, x: Value, y: Value, mask: u64, want: u64, cond: IntCC) -> Value {
        let (mx, my) = (self.konst(mask), self.konst(want));
        let (ax, ay) = (self.fb.ins().band(x, mx), self.fb.ins().band(y, mx));
        let cx = self.fb.ins().icmp(cond, ax, my);
        let cy = self.fb.ins().icmp(cond, ay, my);
        self.fb.ins().band(cx, cy)
    }

    fn truth_word(&mut self, c: Value) -> Value {
        let (t, f) = (self.konst(Boxed::sym(TRUE_SYM).to_bits()), self.konst(Boxed::sym(FALSE_SYM).to_bits()));
        self.fb.ins().select(c, t, f)
    }

    /// Both operands are integers: compare or compute on the unboxed values. An arithmetic result
    /// that does not fit the payload goes to `slow`.
    fn int_path(&mut self, op: Binary, x: Value, y: Value, join: cranelift_codegen::ir::Block, slow: cranelift_codegen::ir::Block) {
        let (a, b) = (self.unbox(x), self.unbox(y));
        if op.compares() {
            let cond = match op {
                Binary::Lt => IntCC::SignedLessThan,
                Binary::Le => IntCC::SignedLessThanOrEqual,
                _ => IntCC::Equal,
            };
            let c = self.fb.ins().icmp(cond, a, b);
            let w = self.truth_word(c);
            self.fb.ins().jump(join, &[BlockArg::Value(w)]);
            return;
        }
        let r = match op {
            Binary::Add => self.fb.ins().iadd(a, b),
            Binary::Sub => self.fb.ins().isub(a, b),
            _ => self.fb.ins().imul(a, b),
        };
        let round = self.unbox(r);
        let fits = self.fb.ins().icmp(IntCC::Equal, round, r);
        let boxed = self.fb.create_block();
        self.fb.ins().brif(fits, boxed, &[], slow, &[]);
        self.fb.switch_to_block(boxed);
        let mask = self.konst(PAYLOAD_MASK);
        let payload = self.fb.ins().band(r, mask);
        let tag = self.konst(TAG_PREFIX);
        let w = self.fb.ins().bor(payload, tag);
        self.fb.ins().jump(join, &[BlockArg::Value(w)]);
    }

    /// Both operands are raw doubles. `eq` and an unordered comparison take `slow`.
    fn f64_path(&mut self, op: Binary, x: Value, y: Value, join: cranelift_codegen::ir::Block, slow: cranelift_codegen::ir::Block) {
        let flags = MemFlagsData::new();
        let fx = self.fb.ins().bitcast(types::F64, flags, x);
        let fy = self.fb.ins().bitcast(types::F64, flags, y);
        if matches!(op, Binary::Eq) {
            self.fb.ins().jump(slow, &[]);
            return;
        }
        if op.compares() {
            let unordered = self.fb.ins().fcmp(FloatCC::Unordered, fx, fy);
            let ok = self.fb.create_block();
            self.fb.ins().brif(unordered, slow, &[], ok, &[]);
            self.fb.switch_to_block(ok);
            let cond = if matches!(op, Binary::Lt) { FloatCC::LessThan } else { FloatCC::LessThanOrEqual };
            let c = self.fb.ins().fcmp(cond, fx, fy);
            let w = self.truth_word(c);
            self.fb.ins().jump(join, &[BlockArg::Value(w)]);
            return;
        }
        let r = match op {
            Binary::Add => self.fb.ins().fadd(fx, fy),
            Binary::Sub => self.fb.ins().fsub(fx, fy),
            _ => self.fb.ins().fmul(fx, fy),
        };
        let nan = self.fb.ins().fcmp(FloatCC::Unordered, r, r);
        let ok = self.fb.create_block();
        self.fb.ins().brif(nan, slow, &[], ok, &[]);
        self.fb.switch_to_block(ok);
        let w = self.fb.ins().bitcast(types::I64, flags, r);
        self.fb.ins().jump(join, &[BlockArg::Value(w)]);
    }

    /// The 48-bit payload of an integer word, sign-extended.
    fn unbox(&mut self, word: Value) -> Value {
        let up = self.fb.ins().ishl_imm_s(word, EXTEND_SHIFT);
        self.fb.ins().sshr_imm_s(up, EXTEND_SHIFT)
    }
}
