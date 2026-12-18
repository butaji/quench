//! Multiple values: varargs `(...)`; `(return a b ...)`; the starred forms `(call* f a e)`,
//! `(return* a e)` and `(list* a e)`, whose last operand passes all its values when it is a
//! call, a `send` or `(...)`; `let-values` and `set-values!`.

use super::forms::arity;
use super::{Compiler, Dst, R, Var, list, sym};
use crate::op::Op;
use crate::tree::Tree;

/// `b`/`c` of `Call`, `VarArg`, `Return` and `SetList` for "every value, up to the top".
pub(super) const ALL_RESULTS: u16 = 0;
/// The marker of a vararg function's last parameter, and the form of its varargs.
pub(super) const VARARGS: &str = "...";

/// Where a call's results go: one value to a destination, or `c` results (`Call`'s c: n + 1, or
/// `ALL_RESULTS`) from its base.
#[derive(Clone, Copy)]
pub(super) enum Out {
    Dst(Dst),
    Results(u16),
}

/// A function's parameters without the vararg marker, and whether it was there.
pub(super) fn params_of(params: &[Tree]) -> (&[Tree], bool) {
    match params.split_last() {
        Some((Tree::Sym(s), rest)) if s == VARARGS => (rest, true),
        _ => (params, false),
    }
}

fn is_varargs(e: &Tree) -> bool {
    matches!(e, Tree::List(items) if matches!(items.as_slice(), [Tree::Sym(s)] if s == VARARGS))
}

fn results_field(n: usize) -> R<u16> {
    u16::try_from(n + 1).map_err(|_| "qc: too many values".into())
}

impl Compiler<'_> {
    /// Whether `e` is multi-valued: `(...)`, a call or a `send`, not a special form or operator.
    pub(super) fn multi(&self, e: &Tree) -> bool {
        let Tree::List(items) = e else { return false };
        if let [Tree::Sym(s), Tree::Int(_), inner] = items.as_slice()
            && s == "at"
            && !self.is_bound(s)
        {
            return self.multi(inner);
        }
        match items.first() {
            Some(Tree::Sym(s)) if s == VARARGS || s == "send" || s == "call*" => true,
            Some(Tree::Sym(s)) if !self.is_bound(s) => !super::forms::is_special(s) && !super::operators::is_operator(s),
            Some(_) => true,
            None => false,
        }
    }

    /// The multi-valued `e`'s values from a fresh base register (`c` as `Call`'s): the base.
    pub(super) fn results(&mut self, e: &Tree, c: u16) -> R<u8> {
        let items = list(e)?;
        match items.split_first() {
            Some((Tree::Sym(s), [Tree::Int(line), inner])) if s == "at" && !self.is_bound(s) => {
                let before = self.b().line();
                self.b().set_line(u32::try_from(*line).map_err(|_| "qc: a line is a natural number")?);
                let r = self.results(inner, c);
                self.b().set_line(before);
                r
            }
            Some((Tree::Sym(s), [])) if s == VARARGS => {
                let r = self.temp()?;
                self.emit(Op::VarArg, r, 0, c, 0);
                Ok(r)
            }
            Some((Tree::Sym(s), [obj, name, args @ ..])) if s == "send" && !self.is_bound(s) => self.send_to(obj, name, args, Out::Results(c), false),
            Some((Tree::Sym(s), [head, args @ ..])) if s == "call*" && !self.is_bound(s) => self.call_to(head, args, Out::Results(c), true),
            Some((head, args)) => self.call_to(head, args, Out::Results(c), false),
            None => Err("qc: () is not an expression".into()),
        }
    }

    /// `(...)`: the first vararg for `dst`, all of them in tail position.
    pub(super) fn varargs(&mut self, dst: Dst) -> R<()> {
        if dst == Dst::Tail {
            return self.return_(&[Tree::List(vec![Tree::Sym(VARARGS.into())])], true);
        }
        self.value(dst, |c, r| {
            c.emit(Op::VarArg, r, 0, results_field(1)?, 0);
            Ok(())
        })
    }

    /// `(return e...)`: no value, a tail call or expression, or several values; `(return* ...)`
    /// (`open`) returns all of the last one's.
    pub(super) fn return_(&mut self, args: &[Tree], open: bool) -> R<()> {
        match args {
            [] => {
                self.nil(Dst::Tail);
                Ok(())
            }
            // A tail call returns all its results already: only `(...)` needs `Return` b = 0.
            [e] if !(open && is_varargs(e)) => self.expr(e, Dst::Tail),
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
    fn values(&mut self, e: &Tree, n: usize) -> R<u8> {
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
    pub(super) fn let_values(&mut self, args: &[Tree], dst: Dst) -> R<()> {
        let (binding, body) = args.split_first().ok_or("qc: (let-values ((names...) e) body...)")?;
        let [names, e] = list(binding)? else { return Err("qc: a let-values binding is ((names...) e)".into()) };
        let names = list(names)?;
        let (kept, m) = (self.f().locals.len(), self.mark());
        let base = self.values(e, names.len())?;
        for (i, name) in names.iter().enumerate() {
            self.declare(sym(name)?, base + i as u8);
        }
        self.body(body, dst)?;
        self.end_scope(kept, m, dst);
        Ok(())
    }

    /// `(set-values! (names...) e)`: assigns e's first values to the names; nil.
    pub(super) fn set_values(&mut self, args: &[Tree], dst: Dst) -> R<()> {
        arity("set-values!", args, 2, 2)?;
        let names = list(&args[0])?;
        let m = self.mark();
        let base = self.values(&args[1], names.len())?;
        for (i, name) in names.iter().enumerate() {
            self.store(sym(name)?, base + i as u8)?;
        }
        self.restore(m);
        self.nil(dst);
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
