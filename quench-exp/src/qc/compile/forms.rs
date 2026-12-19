//! The special forms: binding, functions, assignment, loops and quotation.

use super::values::Out;
use super::{Compiler, Dst, R, Var};
use crate::qc::varargs;
use crate::block::Ref;
use crate::op::Op;

/// The special forms' names: a list with one of these heads (unshadowed) is not a call.
const SPECIALS: &[&str] = &[
    "define", "fn", "let", "if", "cond", "and", "or", "do", "set!", "while", "for", "forin", "break", "return", "return*", "call*", "let-values",
    "set-values!", "label", "goto", "quote", "nargs", "get-va", "va-from",
];

pub(super) fn is_special(s: &str) -> bool {
    SPECIALS.contains(&s)
}

pub(super) fn arity(form: &str, args: &[Ref], min: usize, max: usize) -> R<()> {
    if (min..=max).contains(&args.len()) { Ok(()) } else { Err(format!("qc: ({form} ...) takes {min} to {max} arguments, got {}", args.len())) }
}

impl<'h> Compiler<'h> {
    /// The parameters and body of `e` when it is a `(fn params body...)` form.
    fn as_fn(&self, e: Ref) -> Option<&'h [Ref]> {
        self.src.form(e).filter(|(s, _)| *s == "fn").map(|(_, args)| args)
    }

    /// Whether compiling `e` straight into a local's register is safe: it writes its destination
    /// only after reading every operand.
    fn writes_last(&self, e: Ref) -> bool {
        match self.src.list(e) {
            Some(items) => items.first().and_then(|&h| self.src.sym(h)).is_some_and(super::operators::is_single_op),
            None => true,
        }
    }

    pub(super) fn form(&mut self, head: Ref, args: &'h [Ref], dst: Dst) -> R<()> {
        if let Some(s) = self.src.sym(head)
            && !self.is_bound(s)
            && let Some(done) = self.special(s, args, dst)
        {
            return done;
        }
        self.call(head, args, dst)
    }

    fn special(&mut self, s: &str, args: &'h [Ref], dst: Dst) -> Option<R<()>> {
        Some(match s {
            "define" => self.define(args, dst),
            "fn" => self.value(dst, |c, r| c.lambda_into("fn", args, r)),
            "let" => self.let_(args, dst),
            "if" => arity(s, args, 2, 3).and_then(|_| self.if_(args, dst)),
            "cond" => self.cond(args, dst),
            "and" | "or" => self.logic(s == "and", args, dst),
            "do" => self.body(args, dst),
            "set!" => arity(s, args, 2, 2).and_then(|_| self.set(self.sym(args[0])?, args[1], dst)),
            "while" => self.while_(args, dst),
            "for" => self.for_(args, dst),
            "forin" => self.forin(args, dst),
            "break" => arity(s, args, 0, 0).and_then(|_| self.break_()),
            "return" => self.return_(args, false),
            "return*" => self.return_(args, true),
            "call*" => match args.split_first() {
                Some((&f, rest)) => self.call_to(f, rest, Out::Dst(dst), true).map(drop),
                None => Err("qc: (call* f args...)".into()),
            },
            "..." => arity(s, args, 0, 0).and_then(|_| self.varargs(dst)),
            "nargs" => arity(s, args, 0, 0).and_then(|_| self.va_call(varargs::COUNT, args, Out::Dst(dst)).map(drop)),
            "get-va" => arity(s, args, 1, 1).and_then(|_| self.get_va(args[0], dst)),
            "va-from" => arity(s, args, 1, 1).and_then(|_| self.va_call(varargs::FROM, args, Out::Dst(dst)).map(drop)),
            "let-values" => self.let_values(args, dst),
            "set-values!" => self.set_values(args, dst),
            "label" => self.label(args).and_then(|_| self.nil(dst)),
            // `(at LINE e)`; an `at` whose first operand is no constant line is a call.
            "at" => match args {
                &[line, e] if super::notes::is_line(self.src, line) => self.at_line(line, |c| c.expr(e, dst)),
                _ => return None,
            },
            "goto" => self.goto(args),
            "send" => match args {
                &[obj, name, ref rest @ ..] => self.send(obj, name, rest, dst),
                _ => Err("qc: (send obj \"name\" args...)".into()),
            },
            "quote" if dst == Dst::Effect => arity(s, args, 1, 1),
            "quote" => arity(s, args, 1, 1).and_then(|_| self.value(dst, |c, r| c.atom(args[0], r))),
            _ => return self.operator(s, args, dst),
        })
    }

    /// `(define name e)` or `(define (name params...) body...)`: a global.
    fn define(&mut self, args: &'h [Ref], dst: Dst) -> R<()> {
        let (&target, rest) = args.split_first().ok_or("qc: (define) needs a name")?;
        let m = self.mark();
        let r = self.temp()?;
        let name = match self.src.list(target) {
            Some(sig) => {
                let (&name, params) = sig.split_first().ok_or("qc: (define ()) needs a name")?;
                let name = self.sym(name)?;
                self.closure(name, params, rest, r)?;
                name
            }
            None => {
                arity("define", args, 2, 2)?;
                let name = self.sym(target)?;
                match self.as_fn(rest[0]) {
                    Some(f) => self.lambda_into(name, f, r)?,
                    None => self.expr(rest[0], Dst::Reg(r))?,
                }
                name
            }
        };
        self.global(Op::SetGlobal, r, name)?;
        self.restore(m);
        self.nil(dst)?;
        Ok(())
    }

    /// The closure of `(fn params body...)`'s `params body...` into `r`.
    fn lambda_into(&mut self, name: &str, args: &'h [Ref], r: u8) -> R<()> {
        let (&params, body) = args.split_first().ok_or("qc: (fn) needs parameters")?;
        self.closure(name, self.list(params)?, body, r)
    }

    /// Compiles a nested function and makes its closure in `r`.
    fn closure(&mut self, name: &str, params: &'h [Ref], body: &'h [Ref], r: u8) -> R<()> {
        let (params, vararg) = self.params_of(params);
        let p = self.function(name, params, vararg, body)?;
        let i = self.b().child(p)?;
        self.emit(Op::Closure, r, i, 0, 0);
        Ok(())
    }

    /// `(let ((x e) ...) body...)`: sequential binding; a `fn` sees its own name, for recursion.
    fn let_(&mut self, args: &'h [Ref], dst: Dst) -> R<()> {
        let (&bindings, body) = args.split_first().ok_or("qc: (let) needs bindings")?;
        let kept = self.f().locals.len();
        let m = self.mark();
        for &binding in self.list(bindings)? {
            let &[name, e] = self.list(binding)? else { return Err("qc: a let binding is (name expr)".into()) };
            let name = self.sym(name)?;
            let r = self.temp()?;
            match self.as_fn(e) {
                Some(f) => {
                    self.declare(name, r);
                    self.lambda_into(name, f, r)?;
                }
                None => {
                    self.expr(e, Dst::Reg(r))?;
                    self.declare(name, r);
                }
            }
        }
        self.body(body, dst)?;
        self.end_scope(kept, m, dst);
        Ok(())
    }

    fn set(&mut self, name: &str, e: Ref, dst: Dst) -> R<()> {
        let m = self.mark();
        let var = self.resolve(name)?;
        let lambda = self.src.form(e).is_some_and(|(h, _)| h == "fn");
        if lambda && !matches!(var, Var::Global) && self.once.contains(name) {
            self.pending_me = Some(name.into());
        }
        match var {
            Var::Local(r) if self.writes_last(e) => self.expr(e, Dst::Reg(r))?,
            Var::Local(r) => {
                let t = self.operand(e)?;
                self.emit(Op::Move, r, t as u16, 0, 0);
            }
            Var::Upval(i) => {
                let t = self.operand(e)?;
                self.emit(Op::SetUpval, t, i as u16, 0, 0);
            }
            Var::Global => {
                let t = self.operand(e)?;
                self.global(Op::SetGlobal, t, name)?;
            }
        }
        self.pending_me = None;
        self.restore(m);
        self.nil(dst)?;
        Ok(())
    }
}
