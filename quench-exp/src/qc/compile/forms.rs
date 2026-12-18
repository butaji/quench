//! The special forms: binding, functions, assignment, loops and quotation.

use super::{Compiler, Dst, R, Var, list, sym};
use crate::op::Op;
use crate::tree::Tree;

/// The special forms' names: a list with one of these heads (unshadowed) is not a call.
const SPECIALS: &[&str] = &[
    "define", "fn", "let", "if", "cond", "and", "or", "do", "set!", "while", "for", "forin", "break", "return", "return*", "call*", "let-values",
    "set-values!", "label", "goto", "quote",
];

pub(super) fn is_special(s: &str) -> bool {
    SPECIALS.contains(&s)
}

pub(super) fn arity(form: &str, args: &[Tree], min: usize, max: usize) -> R<()> {
    if (min..=max).contains(&args.len()) { Ok(()) } else { Err(format!("qc: ({form} ...) takes {min} to {max} arguments, got {}", args.len())) }
}

/// The parameters and body of `e` when it is a `(fn params body...)` form.
fn as_fn(e: &Tree) -> Option<&[Tree]> {
    match e {
        Tree::List(items) if matches!(items.first(), Some(Tree::Sym(s)) if s == "fn") => Some(&items[1..]),
        _ => None,
    }
}

/// Whether compiling `e` straight into a local's register is safe: it writes its destination only
/// after reading every operand.
fn writes_last(e: &Tree) -> bool {
    match e {
        Tree::List(items) => matches!(items.first(), Some(Tree::Sym(s)) if super::operators::is_single_op(s)),
        _ => true,
    }
}

impl Compiler<'_> {
    pub(super) fn form(&mut self, head: &Tree, args: &[Tree], dst: Dst) -> R<()> {
        if let Tree::Sym(s) = head
            && !self.is_bound(s)
            && let Some(done) = self.special(s, args, dst)
        {
            return done;
        }
        self.call(head, args, dst)
    }

    fn special(&mut self, s: &str, args: &[Tree], dst: Dst) -> Option<R<()>> {
        Some(match s {
            "define" => self.define(args, dst),
            "fn" => self.value(dst, |c, r| c.lambda_into("fn", args, r)),
            "let" => self.let_(args, dst),
            "if" => arity(s, args, 2, 3).and_then(|_| self.if_(args, dst)),
            "cond" => self.cond(args, dst),
            "and" | "or" => self.logic(s == "and", args, dst),
            "do" => self.body(args, dst),
            "set!" => arity(s, args, 2, 2).and_then(|_| self.set(sym(&args[0])?, &args[1], dst)),
            "while" => self.while_(args, dst),
            "for" => self.for_(args, dst),
            "forin" => self.forin(args, dst),
            "break" => arity(s, args, 0, 0).and_then(|_| self.break_()),
            "return" => self.return_(args, false),
            "return*" => self.return_(args, true),
            "call*" => match args.split_first() {
                Some((f, rest)) => self.call_to(f, rest, super::values::Out::Dst(dst), true).map(drop),
                None => Err("qc: (call* f args...)".into()),
            },
            "..." => arity(s, args, 0, 0).and_then(|_| self.varargs(dst)),
            "let-values" => self.let_values(args, dst),
            "set-values!" => self.set_values(args, dst),
            "label" => self.label(args).map(|_| self.nil(dst)),
            // `(at LINE e)`; an `at` whose first operand is no constant line is a call.
            "at" => match args {
                [line @ Tree::Int(_), e] => self.at(line, e, dst),
                _ => return None,
            },
            "goto" => self.goto(args),
            "send" => match args {
                [obj, name, rest @ ..] => self.send(obj, name, rest, dst),
                _ => Err("qc: (send obj \"name\" args...)".into()),
            },
            "quote" if dst == Dst::Effect => arity(s, args, 1, 1),
            "quote" => arity(s, args, 1, 1).and_then(|_| self.value(dst, |c, r| c.atom(&args[0], r))),
            _ => return self.operator(s, args, dst),
        })
    }

    /// `(define name e)` or `(define (name params...) body...)`: a global.
    fn define(&mut self, args: &[Tree], dst: Dst) -> R<()> {
        let (target, rest) = args.split_first().ok_or("qc: (define) needs a name")?;
        let m = self.mark();
        let r = self.temp()?;
        let name = match target {
            Tree::List(sig) => {
                let (name, params) = sig.split_first().ok_or("qc: (define ()) needs a name")?;
                self.closure(sym(name)?, params, rest, r)?;
                sym(name)?
            }
            _ => {
                arity("define", args, 2, 2)?;
                let name = sym(target)?;
                match as_fn(&rest[0]) {
                    Some(f) => self.lambda_into(name, f, r)?,
                    None => self.expr(&rest[0], Dst::Reg(r))?,
                }
                name
            }
        };
        self.global(Op::SetGlobal, r, name)?;
        self.restore(m);
        self.nil(dst);
        Ok(())
    }

    /// The closure of `(fn params body...)`'s `params body...` into `r`.
    fn lambda_into(&mut self, name: &str, args: &[Tree], r: u8) -> R<()> {
        let (params, body) = args.split_first().ok_or("qc: (fn) needs parameters")?;
        self.closure(name, list(params)?, body, r)
    }

    /// Compiles a nested function and makes its closure in `r`.
    fn closure(&mut self, name: &str, params: &[Tree], body: &[Tree], r: u8) -> R<()> {
        let (params, vararg) = super::values::params_of(params);
        let p = self.function(name, params, vararg, body)?;
        let i = self.b().child(p)?;
        self.emit(Op::Closure, r, i, 0, 0);
        Ok(())
    }

    /// `(let ((x e) ...) body...)`: sequential binding; a `fn` sees its own name, for recursion.
    fn let_(&mut self, args: &[Tree], dst: Dst) -> R<()> {
        let (bindings, body) = args.split_first().ok_or("qc: (let) needs bindings")?;
        let kept = self.f().locals.len();
        let m = self.mark();
        for binding in list(bindings)? {
            let [name, e] = list(binding)? else { return Err("qc: a let binding is (name expr)".into()) };
            let name = sym(name)?;
            let r = self.temp()?;
            match as_fn(e) {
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

    fn set(&mut self, name: &str, e: &Tree, dst: Dst) -> R<()> {
        let m = self.mark();
        match self.resolve(name)? {
            Var::Local(r) if writes_last(e) => self.expr(e, Dst::Reg(r))?,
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
        self.restore(m);
        self.nil(dst);
        Ok(())
    }
}
