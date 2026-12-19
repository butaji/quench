//! Multiple values: varargs `(...)`; `(return a b ...)`; the starred forms `(call* f a e)`,
//! `(return* a e)` and `(list* a e)`, whose last operand passes all its values when it is a
//! call, a `send` or `(...)`; `let-values` and `set-values!`.

use super::forms::arity;
use super::{Compiler, Dst, R, Var};
use crate::block::{Atom, Ref};
use crate::op::Op;
use crate::qc::varargs;

/// `b`/`c` of `Call`, `VarArg`, `Return` and `SetList` for "every value, up to the top".
pub(super) const ALL_RESULTS: u16 = 0;
/// The marker of a vararg function's last parameter, and the form of its varargs.
pub(super) const VARARGS: &str = "...";
/// The form of the varargs from an index on: multi-valued, as `(...)`.
const VA_FROM: &str = "va-from";

/// Where a call's results go: one value to a destination, or `c` results (`Call`'s c: n + 1, or
/// `ALL_RESULTS`) from its base.
#[derive(Clone, Copy)]
pub(super) enum Out {
    Dst(Dst),
    Results(u16),
}

fn results_field(n: usize) -> R<u16> {
    u16::try_from(n + 1).map_err(|_| "qc: too many values".into())
}

impl<'h> Compiler<'h> {
    /// A function's parameters without the vararg marker, and whether it was there.
    pub(super) fn params_of(&self, params: &'h [Ref]) -> (&'h [Ref], bool) {
        match params.split_last() {
            Some((&s, rest)) if self.src.sym(s) == Some(VARARGS) => (rest, true),
            _ => (params, false),
        }
    }

    fn is_varargs(&self, e: Ref) -> bool {
        self.src.form(e).is_some_and(|(s, args)| s == VARARGS && args.is_empty())
    }

    /// Whether `e` is multi-valued: `(...)`, a call or a `send`, not a special form or operator.
    pub(super) fn multi(&self, e: Ref) -> bool {
        let Some(items) = self.src.list(e) else { return false };
        if let Some((_, inner)) = self.at_form(e) {
            return self.multi(inner);
        }
        match items.first().map(|&h| self.src.sym(h)) {
            Some(Some(s)) if s == VARARGS || s == "send" || s == "call*" || s == VA_FROM => true,
            Some(Some(s)) if !self.is_bound(s) => !crate::block::heads::SPECIALS.contains(&s) && !super::operators::is_operator(s),
            Some(_) => true,
            None => false,
        }
    }

    /// The multi-valued `e`'s values from a fresh base register (`c` as `Call`'s): the base.
    pub(super) fn results(&mut self, e: Ref, c: u16) -> R<u8> {
        if let Some((line, inner)) = self.at_form(e) {
            return self.at_line(line, |c2| c2.results(inner, c));
        }
        let items = self.list(e)?;
        let head = items.first().and_then(|&h| self.src.sym(h)).filter(|s| !self.is_bound(s) || *s == VARARGS);
        match (head, items) {
            (Some(VARARGS), [_]) => self.all_varargs(c),
            (Some(VA_FROM), [_, i]) => self.va_call(varargs::FROM, std::slice::from_ref(i), Out::Results(c)),
            (Some("send"), &[_, obj, name, ref args @ ..]) => self.send_to(obj, name, args, Out::Results(c), false),
            (Some("call*"), &[_, head, ref args @ ..]) => self.call_to(head, args, Out::Results(c), true),
            (_, &[head, ref args @ ..]) => self.call_to(head, args, Out::Results(c), false),
            (_, []) => Err("qc: () is not an expression".into()),
        }
    }

    /// `(...)` with `c` results (as `VarArg`'s c) in a fresh register.
    fn all_varargs(&mut self, c: u16) -> R<u8> {
        let r = self.temp()?;
        self.emit(Op::VarArg, r, 0, c, 0);
        Ok(r)
    }

    /// A call of the vararg view `native` with `fixed`, then all the varargs, for `out`: its base.
    pub(super) fn va_call(&mut self, native: &str, fixed: &[Ref], out: Out) -> R<u8> {
        let m = self.mark();
        let base = self.out_base(out)?;
        self.global(Op::GetGlobal, base, native)?;
        self.operands(fixed, false, |_, _, _, _| Ok(false))?;
        self.all_varargs(ALL_RESULTS)?;
        self.finish_call(base, 0, true, out)?;
        self.restore(m);
        Ok(base)
    }

    /// `(get-va i)`: a constant `i` reads the varargs up to it in place (`VarArg`), any other
    /// calls the view.
    pub(super) fn get_va(&mut self, i: Ref, dst: Dst) -> R<()> {
        let k = match self.src.atom(i) {
            Atom::Int(k) => u8::try_from(k).ok(),
            _ => None,
        };
        let Some(k) = k else { return self.va_call(varargs::GET, &[i], Out::Dst(dst)).map(drop) };
        let m = self.mark();
        let base = self.base(dst)?;
        self.restore(base);
        for _ in 0..=k {
            self.temp()?;
        }
        self.emit(Op::VarArg, base, 0, results_field(usize::from(k) + 1)?, 0);
        self.deliver(base + k, dst);
        self.restore(m);
        Ok(())
    }

    /// `(...)`: the first vararg for `dst`, all of them in tail position.
    pub(super) fn varargs(&mut self, dst: Dst) -> R<()> {
        if dst == Dst::Tail {
            let m = self.mark();
            self.all_varargs(ALL_RESULTS)?;
            self.emit(Op::Return, m, ALL_RESULTS, 0, 0);
            self.restore(m);
            return Ok(());
        }
        self.value(dst, |c, r| {
            c.emit(Op::VarArg, r, 0, results_field(1)?, 0);
            Ok(())
        })
    }

    /// `(return e...)`: no value, a tail call or expression, or several values; `(return* ...)`
    /// (`open`) returns all of the last one's.
    pub(super) fn return_(&mut self, args: &[Ref], open: bool) -> R<()> {
        match args {
            [] => {
                self.emit(Op::Return0, 0, 0, 0, 0);
                Ok(())
            }
            // A tail call returns all its results already: only `(...)` needs `Return` b = 0.
            &[e] if !(open && self.is_varargs(e)) => self.expr(e, Dst::Tail),
            _ => {
                let m = self.mark();
                let open = self.operands(args, open, |_, _, _, _| Ok(false))?;
                let b = if open { ALL_RESULTS } else { results_field(args.len())? };
                self.emit(Op::Return, m, b, 0, 0);
                self.restore(m);
                Ok(())
            }
        }
    }

    /// `e`'s first `n` values in `n` fresh registers (nil past its values): the first register.
    fn values(&mut self, e: Ref, n: usize) -> R<u8> {
        let base = if self.multi(e) {
            self.results(e, results_field(n)?)?
        } else {
            let r = self.temp()?;
            self.expr(e, Dst::Reg(r))?;
            if n > 1 {
                self.emit(Op::LoadNil, r + 1, (n - 2) as u16, 0, 0);
            }
            r
        };
        self.restore(base);
        for _ in 0..n {
            self.temp()?;
        }
        Ok(base)
    }

    /// `(let-values ((names...) e) body...)`: the names bound to e's first values.
    pub(super) fn let_values(&mut self, args: &'h [Ref], dst: Dst) -> R<()> {
        let (&binding, body) = args.split_first().ok_or("qc: (let-values ((names...) e) body...)")?;
        let &[names, e] = self.list(binding)? else { return Err("qc: a let-values binding is ((names...) e)".into()) };
        let names = self.list(names)?;
        let (kept, m) = (self.f().locals.len(), self.mark());
        let base = self.values(e, names.len())?;
        for (i, &name) in names.iter().enumerate() {
            self.declare(self.sym(name)?, base + i as u8);
        }
        self.body(body, dst)?;
        self.end_scope(kept, m, dst);
        Ok(())
    }

    /// `(set-values! (names...) e)`: assigns e's first values to the names; nil.
    pub(super) fn set_values(&mut self, args: &[Ref], dst: Dst) -> R<()> {
        arity("set-values!", args, 2, 2)?;
        let names = self.list(args[0])?;
        let m = self.mark();
        let base = self.values(args[1], names.len())?;
        for (i, &name) in names.iter().enumerate() {
            self.store(self.sym(name)?, base + i as u8)?;
        }
        self.restore(m);
        self.nil(dst)?;
        Ok(())
    }

    /// Assigns register `src` to `name`.
    fn store(&mut self, name: &str, src: u8) -> R<()> {
        match self.resolve(name)? {
            Var::Local(r) => self.emit(Op::Move, r, src as u16, 0, 0),
            Var::Upval(i) => self.emit(Op::SetUpval, src, i as u16, 0, 0),
            Var::Global => self.global(Op::SetGlobal, src, name)?,
        }
        Ok(())
    }
}
