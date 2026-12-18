//! Loops and the forms that leave them: `while`, `for`, `break` and `return`.

use super::forms::arity;
use super::{Compiler, Dst, Loop, R, list, sym};
use crate::op::Op;
use crate::tree::Tree;

/// The registers of a numeric `for` below its control variable: index, count and step.
const FOR_STATE: u8 = 3;

impl Compiler<'_> {
    /// Compiles `body` as the loop whose locals start at `base`; the `break` jumps it emitted.
    fn looped(&mut self, base: u8, body: impl FnOnce(&mut Self) -> R<()>) -> R<Vec<usize>> {
        self.f().loops.push(Loop { base, breaks: Vec::new() });
        body(self)?;
        Ok(self.f().loops.pop().expect("pushed above").breaks)
    }

    /// `(while c body...)`: nil.
    pub(super) fn while_(&mut self, args: &[Tree], dst: Dst) -> R<()> {
        let (c, body) = args.split_first().ok_or("qc: (while) needs a condition")?;
        let start = self.b().pc();
        let exits = self.test(c, false)?;
        let base = self.mark();
        let breaks = self.looped(base, |c| c.body(body, Dst::Effect))?;
        let back = self.emit_pc(Op::Jmp, 0, 0, 0, 0);
        self.b().patch_to(back, start);
        self.land(&exits);
        self.land(&breaks);
        self.nil(dst);
        Ok(())
    }

    /// `(for (i start limit [step]) body...)`: nil. `ForPrep` and `ForLoop` keep the loop state
    /// at R[a..a+3] and `i` at R[a+3].
    pub(super) fn for_(&mut self, args: &[Tree], dst: Dst) -> R<()> {
        let (head, body) = args.split_first().ok_or("qc: (for) needs (i start limit [step])")?;
        let (name, bounds) = list(head)?.split_first().ok_or("qc: (for) needs a control variable")?;
        arity("for", bounds, 2, 3)?;
        let (kept, m) = (self.f().locals.len(), self.mark());
        let a = self.temp()?;
        self.expr(&bounds[0], Dst::Reg(a))?;
        for b in &bounds[1..] {
            let r = self.temp()?;
            self.expr(b, Dst::Reg(r))?;
        }
        if bounds.len() == 2 {
            let r = self.temp()?;
            self.emit(Op::LoadI, r, 1, 0, 0);
        }
        let prep = self.emit_pc(Op::ForPrep, a, 0, 0, 0);
        let i = self.temp()?;
        debug_assert_eq!(i, a + FOR_STATE);
        self.declare(sym(name)?, i);
        let start = self.b().pc();
        let breaks = self.looped(i, |c| c.body(body, Dst::Effect))?;
        self.end_scope(kept, i, Dst::Effect);
        let back = self.emit_pc(Op::ForLoop, a, 0, 0, 0);
        self.b().patch_to(back, start);
        self.land(&[prep]);
        self.land(&breaks);
        self.restore(m);
        self.nil(dst);
        Ok(())
    }

    /// `(break)`: leaves the innermost loop, closing the upvalues of its captured locals.
    pub(super) fn break_(&mut self) -> R<()> {
        let base = self.f().loops.last().ok_or("qc: (break) outside a loop")?.base;
        if self.f().locals.iter().any(|l| l.captured && l.reg >= base) {
            self.emit(Op::Close, base, 0, 0, 0);
        }
        let j = self.emit_pc(Op::Jmp, 0, 0, 0, 0);
        self.f().loops.last_mut().expect("checked above").breaks.push(j);
        Ok(())
    }

    /// `(return [e])`: returns `e`, or nothing.
    pub(super) fn return_(&mut self, args: &[Tree]) -> R<()> {
        match args.first() {
            Some(e) => self.expr(e, Dst::Tail),
            None => {
                self.nil(Dst::Tail);
                Ok(())
            }
        }
    }
}
