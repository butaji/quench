//! Calls and the forms that need their operands in consecutive registers above a base: calls
//! (`Call`, `TailCall` in tail position) and `list` (`NewTable` + `SetList`).

use super::{Compiler, Dst, R, string_literal};
use crate::op::Op;
use crate::qc::builder::op_named;
use crate::tree::Tree;

/// Items stored per `SetList`, as Lua's compiler flushes (LFIELDS_PER_FLUSH).
const ITEMS_PER_FLUSH: usize = 50;
/// The compiler primitive whose op-name argument is resolved to its opcode at compile time.
const EMIT: &str = "emit";
/// `Call`'s c for a call whose results are dropped, and for one result.
const NO_RESULTS: u16 = 1;
const ONE_RESULT: u16 = 2;

impl Compiler<'_> {
    /// The base register for a value built above it: the destination itself when it is the top
    /// temporary, else a fresh one.
    fn base(&mut self, dst: Dst) -> R<u8> {
        match dst {
            Dst::Reg(r) if r + 1 == self.mark() => Ok(r),
            _ => self.temp(),
        }
    }

    /// Moves the value built at `base` to `dst`.
    fn deliver(&mut self, base: u8, dst: Dst) {
        match dst {
            Dst::Reg(r) if r != base => self.emit(Op::Move, r, base as u16, 0, 0),
            Dst::Tail => self.emit(Op::Return1, base, 0, 0, 0),
            _ => {}
        }
    }

    pub(super) fn call(&mut self, head: &Tree, args: &[Tree], dst: Dst) -> R<()> {
        let m = self.mark();
        let base = self.base(dst)?;
        self.expr(head, Dst::Reg(base))?;
        let emit_op = matches!(head, Tree::Sym(s) if s == EMIT && !self.is_bound(s));
        for (i, a) in args.iter().enumerate() {
            let r = self.temp()?;
            match string_literal(a).and_then(op_named).filter(|_| emit_op && i == 1) {
                Some(op) => self.emit(Op::LoadI, r, op as u16, 0, 0),
                None => self.expr(a, Dst::Reg(r))?,
            }
        }
        self.finish_call(base, args.len() + 1, dst)?;
        self.restore(m);
        Ok(())
    }

    /// The call of `base` with the `n` values above it (the callee's arguments), for `dst`.
    fn finish_call(&mut self, base: u8, n: usize, dst: Dst) -> R<()> {
        let b = u16::try_from(n).map_err(|_| "qc: too many arguments".to_string())?;
        match dst {
            Dst::Tail => self.emit(Op::TailCall, base, b, 0, 0),
            Dst::Effect => self.emit(Op::Call, base, b, NO_RESULTS, 0),
            Dst::Reg(_) => {
                self.emit(Op::Call, base, b, ONE_RESULT, 0);
                self.deliver(base, dst);
            }
        }
        Ok(())
    }

    /// `(send obj "name" args...)`: `SelfOp` puts the method at the base and the object above
    /// it, the arguments follow.
    pub(super) fn send(&mut self, obj: &Tree, name: &Tree, args: &[Tree], dst: Dst) -> R<()> {
        let name = string_literal(name).ok_or("qc: (send obj \"name\" args...) needs a constant name")?;
        let m = self.mark();
        let base = self.base(dst)?;
        let o = self.operand(obj)?;
        let k = self.string_const(name)?;
        let site = self.b().site()?;
        self.emit(Op::SelfOp, base, o as u16, k, site);
        self.restore(base + 1);
        self.temp()?;
        for a in args {
            let r = self.temp()?;
            self.expr(a, Dst::Reg(r))?;
        }
        self.finish_call(base, args.len() + 2, dst)?;
        self.restore(m);
        Ok(())
    }

    /// `(list a b ...)`: a 1-based array table.
    pub(super) fn list(&mut self, items: &[Tree], dst: Dst) -> R<()> {
        let m = self.mark();
        let base = self.base(dst)?;
        self.emit(Op::NewTable, base, items.len().min(u16::MAX as usize) as u16, 0, 0);
        for (n, chunk) in items.chunks(ITEMS_PER_FLUSH).enumerate() {
            for item in chunk {
                let r = self.temp()?;
                self.expr(item, Dst::Reg(r))?;
            }
            self.emit(Op::SetList, base, chunk.len() as u16, (n * ITEMS_PER_FLUSH) as u16, 0);
            self.restore(base + 1);
        }
        self.deliver(base, dst);
        self.restore(m);
        Ok(())
    }
}
