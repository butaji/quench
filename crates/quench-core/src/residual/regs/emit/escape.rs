//! The escapes of register code. A `reset` opens a mark in its frame and runs its body in place:
//! the body's value is the reset's, and an `Abort` inside it (or in a call it makes) resumes at the
//! mark with the value. A `shift` whose continuation is unused is an `Abort` of its body's value;
//! one that resumes its continuation is not register code (the closure printer keeps it).

use super::{Emitter, Res, Sink};
use crate::residual::compile::mentions;
use crate::residual::regs::Ins;
use crate::term::T;

impl Emitter<'_> {
    pub(super) fn escape(&mut self, items: &[T], sink: Sink) -> Res {
        let head = items.first().and_then(|&h| self.store.as_sym(h)).map(|s| self.store.name(s));
        match (head, items) {
            (Some("reset"), &[_, body]) => self.reset_form(body, sink),
            (Some("shift"), &[_, k, body]) => self.shift_form(k, body, sink),
            _ => Err("a form without register code".into()),
        }
    }

    fn reset_form(&mut self, body: T, sink: Sink) -> Res {
        let dst = self.alloc()?;
        let enter = self.push(Ins::Enter { to: 0, dst });
        self.expr(body, Sink::Dst(dst))?;
        self.push(Ins::Leave);
        let here = self.here();
        self.patch(enter, here);
        self.finish(dst, sink);
        Ok(())
    }

    fn shift_form(&mut self, k: T, body: T, sink: Sink) -> Res {
        if mentions(self.store, body, k) {
            return Err("a shift that resumes its continuation is not printed yet".into());
        }
        let src = self.operand(body)?;
        self.push(Ins::Abort { src });
        self.finish(src, sink);
        Ok(())
    }
}
