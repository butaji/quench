//! Control: tests compiled to jumps (comparisons fused into `Jlt` and friends), `if`, `cond`,
//! `and` and `or`.

use super::{Compiler, Dst, NIL, R};
use crate::block::{Atom, Ref};
use crate::op::Op;

/// A comparison's ops: on two registers, against an immediate right operand, against an
/// immediate left operand; and whether the register form swaps its operands.
struct Compare {
    reg: Op,
    imm: Op,
    imm_left: Op,
    swap: bool,
}

fn comparison(s: &str) -> Option<Compare> {
    let (reg, imm, imm_left, swap) = match s {
        "<" => (Op::Jlt, Op::JltI, Op::JgtI, false),
        "<=" => (Op::Jle, Op::JleI, Op::JgeI, false),
        ">" => (Op::Jlt, Op::JgtI, Op::JltI, true),
        ">=" => (Op::Jle, Op::JgeI, Op::JleI, true),
        "=" => (Op::Jeq, Op::JeqI, Op::JeqI, false),
        _ => return None,
    };
    Some(Compare { reg, imm, imm_left, swap })
}

pub(super) fn is_comparison(s: &str) -> bool {
    comparison(s).is_some()
}

impl<'h> Compiler<'h> {
    /// `t` as a signed 16-bit immediate.
    pub(super) fn immediate(&self, t: Ref) -> Option<u16> {
        match self.src.atom(t) {
            Atom::Int(i) => i16::try_from(i).ok().map(|i| i as u16),
            _ => None,
        }
    }

    /// Whether `t` is a number constant.
    pub(super) fn number(&self, t: Ref) -> bool {
        matches!(self.src.atom(t), Atom::Float(_) | Atom::Int(_))
    }

    /// Whether `t` is a constant that `JeqK` can compare against.
    fn eq_constant(&self, t: Ref) -> bool {
        self.string_literal(t).is_some() || self.number(t)
    }

    /// Points every jump of `jumps` here.
    pub(super) fn land(&mut self, jumps: &[usize]) {
        let here = self.b().pc();
        for &j in jumps {
            self.b().patch_to(j, here);
        }
    }

    fn jump(&mut self) -> usize {
        self.emit_pc(Op::Jmp, 0, 0, 0, 0)
    }

    /// Compiles `e` as a test: the returned jumps are taken when its truthiness is `jump_if`.
    pub(super) fn test(&mut self, e: Ref, jump_if: bool) -> R<Vec<usize>> {
        if let Some((s, args)) = self.special_form(e) {
            match (s, args) {
                ("not", &[x]) => return self.test(x, !jump_if),
                ("and", _) => return self.test_logic(true, args, jump_if),
                ("or", _) => return self.test_logic(false, args, jump_if),
                (_, &[l, r]) if is_comparison(s) => return self.compare(s, l, r, jump_if).map(|j| vec![j]),
                _ => {}
            }
        }
        let m = self.mark();
        let r = self.operand(e)?;
        self.restore(m);
        Ok(vec![self.emit_pc(Op::Test, r, 0, !jump_if as u16, 0)])
    }

    /// `and` (`all`) or `or` as a test. The operands that decide the whole jump out; the others
    /// fall through to the next operand.
    fn test_logic(&mut self, all: bool, args: &[Ref], jump_if: bool) -> R<Vec<usize>> {
        let Some((&last, init)) = args.split_last() else { return self.test(Ref::bool(all), jump_if) };
        let mut out = Vec::new();
        let mut next = Vec::new();
        for &a in init {
            let decides = jump_if != all;
            let js = self.test(a, !all)?;
            if decides { out.extend(js) } else { next.extend(js) }
        }
        out.extend(self.test(last, jump_if)?);
        self.land(&next);
        Ok(out)
    }

    /// A fused compare-and-jump, taken when `(s l r)` is `jump_if`.
    fn compare(&mut self, s: &str, l: Ref, r: Ref, jump_if: bool) -> R<usize> {
        let cmp = comparison(s).expect("a comparison");
        let flag = !jump_if as u16;
        let m = self.mark();
        let j = if let Some(i) = self.immediate(r) {
            let a = self.operand(l)?;
            self.emit_pc(cmp.imm, a, i, flag, 0)
        } else if let Some(i) = self.immediate(l) {
            let a = self.operand(r)?;
            self.emit_pc(cmp.imm_left, a, i, flag, 0)
        } else if cmp.reg == Op::Jeq && (self.eq_constant(r) || self.eq_constant(l)) {
            let (x, k) = if self.eq_constant(r) { (l, r) } else { (r, l) };
            let a = self.operand(x)?;
            let k = self.literal(k)?;
            self.emit_pc(Op::JeqK, a, k, flag, 0)
        } else {
            let (x, y) = if cmp.swap { (r, l) } else { (l, r) };
            let a = self.operand(x)?;
            let b = self.operand(y)?;
            self.emit_pc(cmp.reg, a, b as u16, flag, 0)
        };
        self.restore(m);
        Ok(j)
    }

    /// A comparison's value as a boolean in `r`.
    pub(super) fn boolean(&mut self, s: &str, l: Ref, rr: Ref, r: u8) -> R<()> {
        let no = [self.compare(s, l, rr, false)?];
        self.emit(Op::LoadBool, r, 1, 0, 0);
        let done = self.jump();
        self.land(&no);
        self.emit(Op::LoadBool, r, 0, 0, 0);
        self.land(&[done]);
        Ok(())
    }

    /// Tests `c`, compiles `then` when it holds and `other` when not.
    fn branch(&mut self, c: Ref, dst: Dst, then: impl FnOnce(&mut Self) -> R<()>, other: Option<impl FnOnce(&mut Self) -> R<()>>) -> R<()> {
        let no = self.test(c, false)?;
        then(self)?;
        let Some(other) = other else {
            self.land(&no);
            return Ok(());
        };
        let done = (dst != Dst::Tail).then(|| self.jump());
        self.land(&no);
        other(self)?;
        self.land(done.as_slice());
        Ok(())
    }

    pub(super) fn if_(&mut self, args: &'h [Ref], dst: Dst) -> R<()> {
        let other = match (args.get(2), dst) {
            (None, Dst::Effect) => None,
            (e, _) => Some(move |c: &mut Self| c.expr(e.copied().unwrap_or(NIL), dst)),
        };
        self.branch(args[0], dst, |c| c.expr(args[1], dst), other)
    }

    pub(super) fn cond(&mut self, clauses: &'h [Ref], dst: Dst) -> R<()> {
        let Some((&clause, rest)) = clauses.split_first() else {
            self.nil(dst);
            return Ok(());
        };
        let (&test, body) = self.list(clause)?.split_first().ok_or("qc: an empty cond clause")?;
        if self.src.sym(test) == Some("else") {
            return self.body(body, dst);
        }
        let other = (!rest.is_empty() || dst != Dst::Effect).then_some(move |c: &mut Self| c.cond(rest, dst));
        self.branch(test, dst, |c| c.body(body, dst), other)
    }

    /// `and` (`all`) or `or` for a value: each operand into the destination until one decides.
    pub(super) fn logic(&mut self, all: bool, args: &[Ref], dst: Dst) -> R<()> {
        let Some((&last, init)) = args.split_last() else { return self.value(dst, |c, r| c.atom(Ref::bool(all), r)) };
        if dst == Dst::Effect {
            let decided = self.test_logic(all, init, !all)?;
            self.expr(last, dst)?;
            self.land(&decided);
            return Ok(());
        }
        if dst == Dst::Tail {
            // The last operand is in tail position (a call there is a `TailCall`); a deciding
            // operand returns its own value.
            let r = self.temp()?;
            let done = self.deciders(all, init, r)?;
            self.expr(last, Dst::Tail)?;
            self.land(&done);
            self.emit(Op::Return1, r, 0, 0, 0);
            self.restore(r);
            return Ok(());
        }
        self.value(dst, |c, r| {
            let done = c.deciders(all, init, r)?;
            c.expr(last, Dst::Reg(r))?;
            c.land(&done);
            Ok(())
        })
    }

    /// Each operand into `r`, with the jump taken when it decides an `and` (`all`) or `or`.
    fn deciders(&mut self, all: bool, operands: &[Ref], r: u8) -> R<Vec<usize>> {
        let mut done = Vec::new();
        for &a in operands {
            self.expr(a, Dst::Reg(r))?;
            done.push(self.emit_pc(Op::Test, r, 0, all as u16, 0));
        }
        Ok(done)
    }
}
