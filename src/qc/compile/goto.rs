//! `(label name)` and `(goto name)`, as Lua's: a goto jumps to a visible label of its function,
//! backward or forward, never into the scope of a local; leaving the scope of a captured local
//! closes its upvalue. A label is visible until its loop or binding scope ends.

use super::{Compiler, R};
use crate::block::Ref;
use crate::op::{Ins, Op};

/// A label: its pc and the register level (the first free register) where it stands.
pub(super) struct Label {
    name: Ref,
    pc: usize,
    level: u8,
    /// The locals in scope at the label: it is dropped when they are.
    nlocals: usize,
}

/// A goto waiting for its label: its `Jmp`, the `Close` before it (when a captured local was
/// live, its register patched to the label's level) and its level.
pub(super) struct Goto {
    name: Ref,
    jmp: usize,
    close: Option<usize>,
    level: u8,
}

impl Compiler<'_> {
    fn captured_from(&mut self, level: u8) -> bool {
        self.f().locals.iter().any(|l| l.captured && l.reg >= level)
    }

    /// `(label name)`: resolves the pending gotos to it.
    pub(super) fn label(&mut self, args: &[Ref]) -> R<()> {
        let &[name] = args else { return Err("qc: (label name)".into()) };
        let name = self.name(name)?;
        if self.f().labels.iter().any(|l| l.name == name) {
            return Err(format!("qc: label '{}' already defined", self.sym(name)?));
        }
        let (pc, level, nlocals) = (self.b().pc(), self.mark(), self.f().locals.len());
        let (hits, rest): (Vec<Goto>, Vec<Goto>) = std::mem::take(&mut self.f().gotos).into_iter().partition(|g| g.name == name);
        self.f().gotos = rest;
        for g in hits {
            if g.level < level {
                return Err(format!("qc: <goto {}> jumps into the scope of a local", self.sym(name)?));
            }
            if let Some(c) = g.close {
                self.b().proto.code[c] = Ins::new(Op::Close, level, 0, 0, 0);
            }
            self.b().patch_to(g.jmp, pc);
        }
        self.f().labels.push(Label { name, pc, level, nlocals });
        Ok(())
    }

    /// `(goto name)`: a jump to a visible label behind, or one pending until its label.
    pub(super) fn goto(&mut self, args: &[Ref]) -> R<()> {
        let &[name] = args else { return Err("qc: (goto name)".into()) };
        let name = self.name(name)?;
        let level = self.mark();
        let known = self.f().labels.iter().find(|l| l.name == name).map(|l| (l.pc, l.level));
        match known {
            Some((pc, to)) => {
                if self.captured_from(to) {
                    self.emit(Op::Close, to, 0, 0, 0);
                }
                let j = self.emit_pc(Op::Jmp, 0, 0, 0, 0);
                self.b().patch_to(j, pc);
            }
            None => {
                let close = self.captured_from(0).then(|| self.emit_pc(Op::Close, 0, 0, 0, 0));
                let jmp = self.emit_pc(Op::Jmp, 0, 0, 0, 0);
                self.f().gotos.push(Goto { name, jmp, close, level });
            }
        }
        Ok(())
    }

    /// Drops the labels defined since `nlabels` or among locals past `kept`: their scope ended.
    pub(super) fn drop_labels(&mut self, nlabels: usize, kept: usize) {
        let f = self.f();
        let mut i = 0;
        f.labels.retain(|l| {
            i += 1;
            i <= nlabels && l.nlocals <= kept
        });
    }

    /// At a function's end: a goto still pending has no visible label.
    pub(super) fn check_gotos(&mut self) -> R<()> {
        match self.f().gotos.first().map(|g| g.name) {
            Some(name) => Err(format!("qc: no visible label '{}' for <goto>", self.sym(name)?)),
            None => Ok(()),
        }
    }
}
