//! Operators compiled inline, each to a single op (or a fused compare-and-jump): arithmetic,
//! comparisons, `not`, `len`, `get`, `put!`, `..`, `table` and the list constructors.

use super::branch::is_comparison;
use super::{Compiler, Dst, R};
use crate::block::Ref;
use crate::op::Op;

const BINARY: &[(&str, Op)] = &[
    ("+", Op::Add),
    ("-", Op::Sub),
    ("*", Op::Mul),
    ("/", Op::Div),
    ("//", Op::IDiv),
    ("%", Op::Mod),
    ("^", Op::Pow),
    ("&", Op::BAnd),
    ("|", Op::BOr),
    ("~", Op::BXor),
    ("<<", Op::Shl),
    (">>", Op::Shr),
];
const UNARY: &[(&str, Op)] = &[("-", Op::Unm), ("~", Op::BNot), ("not", Op::Not), ("len", Op::Len)];
/// Arithmetic with a constant right operand.
const WITH_CONSTANT: &[(Op, Op)] = &[(Op::Add, Op::AddK), (Op::Sub, Op::SubK), (Op::Mul, Op::MulK), (Op::Mod, Op::ModK)];
/// Arithmetic whose operands may change places (as Lua's compiler takes a left constant).
const COMMUTATIVE: &[Op] = &[Op::Add, Op::Mul];
/// Operators that read every operand before writing their destination.
const READ_THEN_WRITE: &[&str] = &["get", "..", "table", "quote"];

fn lookup<T: Copy>(table: &[(&str, T)], s: &str) -> Option<T> {
    table.iter().find(|(n, _)| *n == s).map(|&(_, v)| v)
}

/// Whether `(s ...)` is an operator that writes its destination only after reading its operands.
pub(super) fn is_single_op(s: &str) -> bool {
    lookup(BINARY, s).or_else(|| lookup(UNARY, s)).is_some() || is_comparison(s) || READ_THEN_WRITE.contains(&s)
}

/// Whether `(s ...)` is an operator form rather than a call.
pub(super) fn is_operator(s: &str) -> bool {
    is_single_op(s) || ["put!", "list", "list*"].contains(&s)
}

impl<'h> Compiler<'h> {
    pub(super) fn operator(&mut self, s: &str, args: &'h [Ref], dst: Dst) -> Option<R<()>> {
        Some(match (s, args) {
            (_, &[x]) if lookup(UNARY, s).is_some() => {
                let op = lookup(UNARY, s)?;
                self.value(dst, |c, r| c.unary(op, x, r))
            }
            (_, &[l, rr]) if lookup(BINARY, s).is_some() => {
                let op = lookup(BINARY, s)?;
                self.value(dst, |c, r| c.binary(op, l, rr, r))
            }
            (_, &[l, rr]) if is_comparison(s) => self.value(dst, |c, r| c.boolean(s, l, rr, r)),
            ("get", &[t, k]) => self.value(dst, |c, r| c.get(t, k, r)),
            ("put!", &[t, k, v]) => self.put(t, k, v).and_then(|_| self.nil(dst)),
            ("..", [_, _, ..]) => self.value(dst, |c, r| c.concat(args, r)),
            ("table", []) => self.value(dst, |c, r| { c.emit(Op::NewTable, r, 0, 0, 0); Ok(()) }),
            ("list", _) => self.list_of(args, false, dst),
            ("list*", _) => self.list_of(args, true, dst),
            _ => return None,
        })
    }

    fn unary(&mut self, op: Op, x: Ref, r: u8) -> R<()> {
        let m = self.mark();
        let b = self.operand(x)?;
        self.restore(m);
        self.emit(op, r, b as u16, 0, 0);
        self.note_operands(x, None)
    }

    fn binary(&mut self, op: Op, l: Ref, rr: Ref, r: u8) -> R<()> {
        let m = self.mark();
        // A commutative operator with a number on the left takes it as its constant operand.
        let (l, rr) = if COMMUTATIVE.contains(&op) && self.number(l) && !self.number(rr) { (rr, l) } else { (l, rr) };
        let (op, b, c) = self.binary_operands(op, l, rr)?;
        self.restore(m);
        self.emit(op, r, b, c, 0);
        self.note_operands(l, Some(rr))
    }

    /// The op and its b and c for `(op l rr)`: an immediate or constant form when one applies.
    fn binary_operands(&mut self, op: Op, l: Ref, rr: Ref) -> R<(Op, u16, u16)> {
        let negated = self.immediate(rr).and_then(|i| (i as i16).checked_neg()).map(|i| i as u16);
        let (imm, x) = match op {
            Op::Add => (self.immediate(rr), l),
            Op::Sub => (negated, l),
            _ => (None, l),
        };
        if let Some(i) = imm {
            return Ok((Op::AddI, self.operand(x)? as u16, i));
        }
        let with_constant = WITH_CONSTANT.iter().find(|(o, _)| *o == op).map(|&(_, k)| k);
        if let Some(kop) = with_constant.filter(|_| self.number(rr)) {
            let a = self.operand(l)?;
            return Ok((kop, a as u16, self.literal(rr)?));
        }
        let a = self.operand(l)?;
        Ok((op, a as u16, self.operand(rr)? as u16))
    }

    fn get(&mut self, t: Ref, k: Ref, r: u8) -> R<()> {
        let m = self.mark();
        let tb = self.operand(t)? as u16;
        if let Some(name) = self.string_literal(k) {
            let k = self.string_const(name)?;
            let site = self.b().site()?;
            self.emit(Op::GetField, r, tb, k, site);
        } else if let Some(i) = self.immediate(k) {
            self.emit(Op::GetIndexI, r, tb, i, 0);
        } else {
            let kr = self.operand(k)?;
            self.emit(Op::GetIndex, r, tb, kr as u16, 0);
        }
        self.note_operands(t, None)?;
        self.restore(m);
        Ok(())
    }

    fn put(&mut self, t: Ref, k: Ref, v: Ref) -> R<()> {
        let m = self.mark();
        let tb = self.operand(t)?;
        if let Some(name) = self.string_literal(k) {
            let k = self.string_const(name)?;
            let vr = self.operand(v)?;
            let site = self.b().site()?;
            self.emit(Op::SetField, tb, k, vr as u16, site);
        } else if let Some(i) = self.immediate(k) {
            let vr = self.operand(v)?;
            self.emit(Op::SetIndexI, tb, i, vr as u16, 0);
        } else {
            let kr = self.operand(k)?;
            let vr = self.operand(v)?;
            self.emit(Op::SetIndex, tb, kr as u16, vr as u16, 0);
        }
        self.note_operands(t, None)?;
        self.restore(m);
        Ok(())
    }

    /// `(.. a b ...)`: the operands in consecutive registers.
    fn concat(&mut self, args: &[Ref], r: u8) -> R<()> {
        let m = self.mark();
        for &a in args {
            let t = self.temp()?;
            self.expr(a, Dst::Reg(t))?;
        }
        self.restore(m);
        self.emit(Op::Concat, r, m as u16, (m as usize + args.len() - 1) as u16, 0);
        Ok(())
    }
}
