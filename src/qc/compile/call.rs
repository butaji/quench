//! Calls and the forms that need their operands in consecutive registers above a base: calls
//! (`Call`, `TailCall` in tail position) and `list` (`NewTable` + `SetList`).

use super::values::{ALL_RESULTS, Out};
use super::{Compiler, Dst, R, Var};
use crate::block::Ref;
use crate::op::Op;
use crate::qc::builder::op_named;

/// Items stored per `SetList`, as Lua's compiler flushes (LFIELDS_PER_FLUSH).
const ITEMS_PER_FLUSH: usize = 50;
/// The compiler primitive whose op-name argument is resolved to its opcode at compile time.
const EMIT: &str = "emit";
/// `Call`'s c for a call whose results are dropped, and for one result.
const NO_RESULTS: u16 = 1;
const ONE_RESULT: u16 = 2;

impl<'h> Compiler<'h> {
    /// The base register for a value built above it: the destination itself when it is the top
    /// temporary, else a fresh one.
    pub(super) fn base(&mut self, dst: Dst) -> R<u8> {
        match dst {
            Dst::Reg(r) if r + 1 == self.mark() => Ok(r),
            _ => self.temp(),
        }
    }

    /// Moves the value built at `base` to `dst`.
    pub(super) fn deliver(&mut self, base: u8, dst: Dst) {
        match dst {
            Dst::Reg(r) if r != base => self.emit(Op::Move, r, base as u16, 0, 0),
            Dst::Tail => self.emit(Op::Return1, base, 0, 0, 0),
            _ => {}
        }
    }

    pub(super) fn call(&mut self, head: Ref, args: &'h [Ref], dst: Dst) -> R<()> {
        if dst == Dst::Tail && self.self_jump(head, args)? {
            return Ok(());
        }
        self.call_to(head, args, Out::Dst(dst), false).map(drop)
    }

    /// A tail call of the lambda being compiled, by the name it is the one value of (`once.rs`), is
    /// a jump to its start with the arguments in the parameters' registers: no callee load and no
    /// frame reuse. It needs fixed arity and no captured local (a jump would not close them).
    fn self_jump(&mut self, head: Ref, args: &'h [Ref]) -> R<bool> {
        let Some(name) = self.src.sym(head) else { return Ok(false) };
        let f = self.f();
        if f.vararg || f.me.as_deref() != Some(name) || args.len() != f.arity || f.locals.iter().any(|l| l.captured) {
            return Ok(false);
        }
        if !matches!(self.resolve(name)?, Var::Upval(_)) {
            return Ok(false);
        }
        let m = self.mark();
        let first = usize::from(self.mark());
        self.operands(args, false, |_, _, _, _| Ok(false))?;
        for i in 0..args.len() {
            self.emit(Op::Move, i as u8, (first + i) as u16, 0, 0);
        }
        let back = self.emit_pc(Op::Jmp, 0, 0, 0, 0);
        self.b().patch_to(back, 0);
        self.restore(m);
        Ok(true)
    }

    /// A call whose results go to `out`, passing all of the last argument's values when `open`
    /// (`call*`); its base register.
    pub(super) fn call_to(&mut self, head: Ref, args: &'h [Ref], out: Out, open: bool) -> R<u8> {
        let m = self.mark();
        let base = self.out_base(out)?;
        self.expr(head, Dst::Reg(base))?;
        let emit_op = self.src.sym(head).is_some_and(|s| s == EMIT && !self.is_bound(s));
        let open = self.operands(args, open, |c, i, a, r| match c.string_literal(a).and_then(op_named).filter(|_| emit_op && i == 1) {
            Some(op) => {
                c.emit(Op::LoadI, r, op as u16, 0, 0);
                Ok(true)
            }
            None => Ok(false),
        })?;
        let pc = self.finish_call(base, args.len() + 1, open, out)?;
        self.note(pc, crate::proto::slot::CALLEE, head)?;
        self.restore(m);
        Ok(base)
    }

    /// The base of a value built above it for `out`: an open result list starts at the top.
    pub(super) fn out_base(&mut self, out: Out) -> R<u8> {
        match out {
            Out::Dst(dst) => self.base(dst),
            Out::Results(_) => self.temp(),
        }
    }

    /// Each of `items` into a fresh register, the last one with all its values when `open_last`
    /// and it is multi-valued: whether it was. `special` may compile an item itself.
    pub(super) fn operands(&mut self, items: &[Ref], open_last: bool, mut special: impl FnMut(&mut Self, usize, Ref, u8) -> R<bool>) -> R<bool> {
        for (i, &a) in items.iter().enumerate() {
            if open_last && i + 1 == items.len() && self.multi(a) {
                self.results(a, ALL_RESULTS)?;
                return Ok(true);
            }
            let r = self.temp()?;
            if !special(self, i, a, r)? {
                self.expr(a, Dst::Reg(r))?;
            }
        }
        Ok(false)
    }

    /// The call of `base` with the `n` values above it (the callee's arguments; up to the top
    /// when `open`), for `out`.
    /// Returns the call's pc.
    pub(super) fn finish_call(&mut self, base: u8, n: usize, open: bool, out: Out) -> R<usize> {
        let pc = self.b().pc();
        let b = if open { ALL_RESULTS } else { u16::try_from(n).map_err(|_| "qc: too many arguments".to_string())? };
        match out {
            Out::Results(c) => self.emit(Op::Call, base, b, c, 0),
            Out::Dst(Dst::Tail) => self.emit(Op::TailCall, base, b, 0, 0),
            Out::Dst(Dst::Effect) => self.emit(Op::Call, base, b, NO_RESULTS, 0),
            Out::Dst(dst) => {
                self.emit(Op::Call, base, b, ONE_RESULT, 0);
                self.deliver(base, dst);
            }
        }
        Ok(pc)
    }

    pub(super) fn send(&mut self, obj: Ref, name: Ref, args: &[Ref], dst: Dst) -> R<()> {
        self.send_to(obj, name, args, Out::Dst(dst), false).map(drop)
    }

    /// `(send obj "name" args...)`: `SelfMethod` (`SelfOp`) puts the method at the base and the object above
    /// it, the arguments follow; the results go to `out`.
    pub(super) fn send_to(&mut self, obj: Ref, name: Ref, args: &[Ref], out: Out, open: bool) -> R<u8> {
        let name = self.string_literal(name).ok_or("qc: (send obj \"name\" args...) needs a constant name")?;
        let m = self.mark();
        let base = self.out_base(out)?;
        let o = self.operand(obj)?;
        let k = self.string_const(name)?;
        let site = self.b().site()?;
        self.emit(Op::SelfMethod, base, o as u16, k, site);
        self.note_operands(obj, None)?;
        self.restore(base + 1);
        self.temp()?;
        let open = self.operands(args, open, |_, _, _, _| Ok(false))?;
        let pc = self.finish_call(base, args.len() + 2, open, out)?;
        self.note_method(pc, name);
        self.restore(m);
        Ok(base)
    }

    /// `(list a b ...)`: a 1-based array table; `(list* ...)` (`open`) takes all of the last
    /// item's values.
    pub(super) fn list_of(&mut self, items: &[Ref], open: bool, dst: Dst) -> R<()> {
        let m = self.mark();
        let base = self.base(dst)?;
        self.emit(Op::NewTable, base, items.len().min(u16::MAX as usize) as u16, 0, 0);
        let chunks = items.len().div_ceil(ITEMS_PER_FLUSH);
        for (n, chunk) in items.chunks(ITEMS_PER_FLUSH).enumerate() {
            let all = self.operands(chunk, open && n + 1 == chunks, |_, _, _, _| Ok(false))?;
            let count = if all { ALL_RESULTS } else { chunk.len() as u16 };
            self.emit(Op::SetList, base, count, (n * ITEMS_PER_FLUSH) as u16, 0);
            self.restore(base + 1);
        }
        self.deliver(base, dst);
        self.restore(m);
        Ok(())
    }
}
