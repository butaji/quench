//! Operators compiled inline, each to a single op (or a fused compare-and-jump): arithmetic,
//! comparisons, `not`, `len`, `get`, `put!`, `..` and `table`.

use super::branch::{immediate, is_comparison};
use super::{Compiler, Dst, R};
use crate::op::Op;
use crate::tree::Tree;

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
/// Operators that read every operand before writing their destination.
const READ_THEN_WRITE: &[&str] = &["get", "..", "table"];

fn lookup<T: Copy>(table: &[(&str, T)], s: &str) -> Option<T> {
    table.iter().find(|(n, _)| *n == s).map(|&(_, v)| v)
}

/// Whether `(s ...)` is an operator that writes its destination only after reading its operands.
pub(super) fn is_single_op(s: &str) -> bool {
    lookup(BINARY, s).or(lookup(UNARY, s)).is_some() || is_comparison(s) || READ_THEN_WRITE.contains(&s)
}

/// The string `k` names when it is a constant field name: `"name"` or `'name`.
fn field_name(k: &Tree) -> Option<&[u8]> {
    match k {
        Tree::Str(s) => Some(s),
        Tree::List(q) => match q.as_slice() {
            [Tree::Sym(quote), Tree::Sym(name)] if quote == "quote" => Some(name.as_bytes()),
            _ => None,
        },
        _ => None,
    }
}

impl Compiler<'_> {
    pub(super) fn operator(&mut self, s: &str, args: &[Tree], dst: Dst) -> Option<R<()>> {
        Some(match (s, args) {
            (_, [x]) if lookup(UNARY, s).is_some() => {
                let op = lookup(UNARY, s)?;
                self.value(dst, |c, r| c.unary(op, x, r))
            }
            (_, [l, rr]) if lookup(BINARY, s).is_some() => {
                let op = lookup(BINARY, s)?;
                self.value(dst, |c, r| c.binary(op, l, rr, r))
            }
            (_, [l, rr]) if is_comparison(s) => self.value(dst, |c, r| c.boolean(s, l, rr, r)),
            ("get", [t, k]) => self.value(dst, |c, r| c.get(t, k, r)),
            ("put!", [t, k, v]) => self.put(t, k, v).map(|_| self.nil(dst)),
            ("..", [_, _, ..]) => self.value(dst, |c, r| c.concat(args, r)),
            ("table", []) => self.value(dst, |c, r| { c.emit(Op::NewTable, r, 0, 0, 0); Ok(()) }),
            ("list", _) => self.list(args, dst),
            _ => return None,
        })
    }

    fn unary(&mut self, op: Op, x: &Tree, r: u8) -> R<()> {
        let m = self.mark();
        let b = self.operand(x)?;
        self.restore(m);
        self.emit(op, r, b as u16, 0, 0);
        Ok(())
    }

    fn binary(&mut self, op: Op, l: &Tree, rr: &Tree, r: u8) -> R<()> {
        let m = self.mark();
        let (op, b, c) = self.binary_operands(op, l, rr)?;
        self.restore(m);
        self.emit(op, r, b, c, 0);
        Ok(())
    }

    /// The op and its b and c for `(op l rr)`: an immediate or constant form when one applies.
    fn binary_operands(&mut self, op: Op, l: &Tree, rr: &Tree) -> R<(Op, u16, u16)> {
        let negated = immediate(rr).and_then(|i| (i as i16).checked_neg()).map(|i| i as u16);
        let (imm, x) = match op {
            Op::Add if immediate(rr).is_some() => (immediate(rr), l),
            Op::Add if immediate(l).is_some() => (immediate(l), rr),
            Op::Sub => (negated, l),
            _ => (None, l),
        };
        if let Some(i) = imm {
            return Ok((Op::AddI, self.operand(x)? as u16, i));
        }
        let with_constant = WITH_CONSTANT.iter().find(|(o, _)| *o == op).map(|&(_, k)| k);
        if let Some(kop) = with_constant.filter(|_| matches!(rr, Tree::Int(_) | Tree::Float(_))) {
            let a = self.operand(l)?;
            let v = self.heap.datum(rr);
            return Ok((kop, a as u16, self.b().constant(v)?));
        }
        let a = self.operand(l)?;
        Ok((op, a as u16, self.operand(rr)? as u16))
    }

    fn get(&mut self, t: &Tree, k: &Tree, r: u8) -> R<()> {
        let m = self.mark();
        let tb = self.operand(t)? as u16;
        if let Some(name) = field_name(k) {
            let k = self.string_const(name)?;
            let site = self.b().site()?;
            self.emit(Op::GetField, r, tb, k, site);
        } else if let Some(i) = immediate(k) {
            self.emit(Op::GetIndexI, r, tb, i, 0);
        } else {
            let kr = self.operand(k)?;
            self.emit(Op::GetIndex, r, tb, kr as u16, 0);
        }
        self.restore(m);
        Ok(())
    }

    fn put(&mut self, t: &Tree, k: &Tree, v: &Tree) -> R<()> {
        let m = self.mark();
        let tb = self.operand(t)?;
        if let Some(name) = field_name(k) {
            let k = self.string_const(name)?;
            let vr = self.operand(v)?;
            let site = self.b().site()?;
            self.emit(Op::SetField, tb, k, vr as u16, site);
        } else if let Some(i) = immediate(k) {
            let vr = self.operand(v)?;
            self.emit(Op::SetIndexI, tb, i, vr as u16, 0);
        } else {
            let kr = self.operand(k)?;
            let vr = self.operand(v)?;
            self.emit(Op::SetIndex, tb, kr as u16, vr as u16, 0);
        }
        self.restore(m);
        Ok(())
    }

    /// `(.. a b ...)`: the operands in consecutive registers.
    fn concat(&mut self, args: &[Tree], r: u8) -> R<()> {
        let m = self.mark();
        for a in args {
            let t = self.temp()?;
            self.expr(a, Dst::Reg(t))?;
        }
        self.restore(m);
        self.emit(Op::Concat, r, m as u16, (m as usize + args.len() - 1) as u16, 0);
        Ok(())
    }
}
