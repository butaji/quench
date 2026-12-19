//! The special forms: binding, functions, assignment, loops and quotation.

use super::values::Out;
use super::{Compiler, Dst, NIL, R, Var};
use crate::qc::varargs;
use crate::block::{Head, Ref};
use crate::op::Op;

pub(super) fn arity(form: &str, args: &[Ref], min: usize, max: usize) -> R<()> {
    if (min..=max).contains(&args.len()) { Ok(()) } else { Err(format!("qc: ({form} ...) takes {min} to {max} arguments, got {}", args.len())) }
}

impl<'h> Compiler<'h> {
    /// The parameters and body of `e` when it is a `(fn params body...)` form.
    fn as_fn(&self, e: Ref) -> Option<&'h [Ref]> {
        self.src.head_form(e).filter(|&(h, _)| h == Head::Fn).map(|(_, args)| args)
    }

    /// Whether compiling `e` straight into a local's register is safe: it writes its destination
    /// only after reading every operand.
    fn writes_last(&self, e: Ref) -> bool {
        match self.src.list(e) {
            Some(items) => items.first().and_then(|&h| Head::of(h)).is_some_and(super::operators::is_single_op),
            None => true,
        }
    }

    pub(super) fn form(&mut self, head: Ref, args: &'h [Ref], dst: Dst) -> R<()> {
        if let Some(h) = Head::of(head)
            && !self.is_bound(h)
            && let Some(done) = self.special(h, args, dst)
        {
            return done;
        }
        self.call(head, args, dst)
    }

    fn special(&mut self, h: Head, args: &'h [Ref], dst: Dst) -> Option<R<()>> {
        let s = h.text();
        Some(match h {
            Head::Define => self.define(args, dst),
            Head::Fn => self.value(dst, |c, r| c.lambda_into("fn", args, r)),
            Head::Let => self.let_(args, dst),
            Head::Letrec => self.letrec(args, dst),
            Head::If => arity(s, args, 2, 3).and_then(|_| self.if_(args, dst)),
            Head::Cond => self.cond(args, dst),
            Head::And | Head::Or => self.logic(h == Head::And, args, dst),
            Head::Do => self.body(args, dst),
            Head::Set => arity(s, args, 2, 2).and_then(|_| self.set(args[0], args[1], dst)),
            Head::While => self.while_(args, dst),
            Head::For => self.for_(args, dst),
            Head::ForIn => self.forin(args, dst),
            Head::Break => arity(s, args, 0, 0).and_then(|_| self.break_()),
            Head::Return => self.return_(args, false),
            Head::ReturnStar => self.return_(args, true),
            Head::CallStar => match args.split_first() {
                Some((&f, rest)) => self.call_to(f, rest, Out::Dst(dst), true).map(drop),
                None => Err("qc: (call* f args...)".into()),
            },
            Head::Ellipsis => arity(s, args, 0, 0).and_then(|_| self.varargs(dst)),
            Head::Nargs => arity(s, args, 0, 0).and_then(|_| self.va_call(varargs::COUNT, args, Out::Dst(dst)).map(drop)),
            Head::GetVa => arity(s, args, 1, 1).and_then(|_| self.get_va(args[0], dst)),
            Head::VaFrom => arity(s, args, 1, 1).and_then(|_| self.va_call(varargs::FROM, args, Out::Dst(dst)).map(drop)),
            Head::LetValues => self.let_values(args, dst),
            Head::SetValues => self.set_values(args, dst),
            Head::Label => self.label(args).and_then(|_| self.nil(dst)),
            // `(at LINE e)`; an `at` whose first operand is no constant line is a call.
            Head::At => match args {
                &[line, e] if super::notes::is_line(self.src, line) => self.at_line(line, |c| c.expr(e, dst)),
                _ => return None,
            },
            Head::Goto => self.goto(args),
            Head::Send => match args {
                &[obj, name, ref rest @ ..] => self.send(obj, name, rest, dst),
                _ => Err("qc: (send obj \"name\" args...)".into()),
            },
            Head::Quote if dst == Dst::Effect => arity(s, args, 1, 1),
            Head::Quote => arity(s, args, 1, 1).and_then(|_| self.value(dst, |c, r| c.atom(args[0], r))),
            _ => return self.operator(h, args, dst),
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
    /// The binding the body ends by naming lives in the destination when that is the top
    /// temporary, so the value is built where it is wanted.
    fn let_(&mut self, args: &'h [Ref], dst: Dst) -> R<()> {
        let (&bindings, body) = args.split_first().ok_or("qc: (let) needs bindings")?;
        let kept = self.f().locals.len();
        let m = self.mark();
        let result = self.edge_form(body, true).and_then(|e| self.var_name(e)).filter(|_| matches!(dst, Dst::Reg(d) if d + 1 == m));
        for &binding in self.list(bindings)? {
            let &[name, e] = self.list(binding)? else { return Err("qc: a let binding is (name expr)".into()) };
            if let Some(r) = self.alias_of(name, e)? {
                let name = self.name(name)?;
                self.push_local(name, r, true);
                continue;
            }
            let name = self.name(name)?;
            let r = match dst {
                Dst::Reg(d) if result == Some(name) => d,
                _ => self.temp()?,
            };
            self.bind(name, e, r, body)?;
        }
        self.body(body, dst)?;
        self.end_scope(kept, m, dst);
        Ok(())
    }

    /// `(letrec* ((name e)...) body...)`: every name is a register, nil until its init runs; the
    /// inits run in order and each sees every name, so they may be mutually recursive.
    fn letrec(&mut self, args: &'h [Ref], dst: Dst) -> R<()> {
        let (&bindings, body) = args.split_first().ok_or("qc: (letrec*) needs bindings")?;
        let (kept, m) = (self.f().locals.len(), self.mark());
        let mut pairs: Vec<(Ref, Ref)> = Vec::new();
        for &binding in self.list(bindings)? {
            let &[name, e] = self.list(binding)? else { return Err("qc: a letrec* binding is (name expr)".into()) };
            let name = self.name(name)?;
            if pairs.iter().any(|&(n, _)| n == name) {
                return Err(format!("qc: letrec* binds {} twice", self.sym(name)?));
            }
            pairs.push((name, e));
        }
        let mut regs = Vec::with_capacity(pairs.len());
        for &(name, _) in &pairs {
            let r = self.temp()?;
            self.nil(Dst::Reg(r))?;
            self.declare(name, r);
            regs.push(r);
        }
        for (&(name, e), r) in pairs.iter().zip(regs) {
            match self.as_fn(e) {
                Some(f) => self.lambda_into(self.sym(name)?, f, r)?,
                None => self.expr(e, Dst::Reg(r))?,
            }
        }
        self.body(body, dst)?;
        self.end_scope(kept, m, dst);
        Ok(())
    }

    /// The register `name` may share: `e`'s, when `e` is a local variable of this function and
    /// nothing assigns either name, so the two always hold one value.
    fn alias_of(&mut self, name: Ref, e: Ref) -> R<Option<u8>> {
        if self.bound.contains_key(&e) || self.bound.contains_key(&name) {
            return Ok(None);
        }
        if self.src.sym(e).is_none() {
            return Ok(None);
        }
        Ok(match self.resolve(e)? {
            Var::Local(r) => Some(r),
            _ => None,
        })
    }

    /// Binds `name` to `e` in register `r` for `body`.
    fn bind(&mut self, name: Ref, e: Ref, r: u8, body: &'h [Ref]) -> R<()> {
        if let Some(f) = self.as_fn(e) {
            self.declare(name, r);
            return self.lambda_into(self.sym(name)?, f, r);
        }
        // A nil that the body first replaces by a function is never read.
        if !(e == NIL && self.first_sets_fn(body, name)) {
            self.expr(e, Dst::Reg(r))?;
        }
        self.declare(name, r);
        Ok(())
    }

    /// Whether `body` starts by setting `name` to a function: `(set! name (fn ...))`.
    fn first_sets_fn(&self, body: &[Ref], name: Ref) -> bool {
        match self.src.head_form(self.edge_form(body, false).unwrap_or(NIL)) {
            Some((Head::Set, &[x, v])) => !self.is_bound(Head::Set) && x == name && self.as_fn(v).is_some(),
            _ => false,
        }
    }

    /// The first (or with `last` the last) form of a body, inside any `do` it starts (ends) with:
    /// the last is the one whose value the body's is.
    fn edge_form(&self, body: &[Ref], last: bool) -> Option<Ref> {
        let &edge = if last { body.last() } else { body.first() }?;
        match self.src.head_form(edge) {
            Some((Head::Do, forms)) if !self.is_bound(Head::Do) => self.edge_form(forms, last),
            _ => Some(edge),
        }
    }

    fn set(&mut self, target: Ref, e: Ref, dst: Dst) -> R<()> {
        let name = self.name(target)?;
        let m = self.mark();
        let var = self.resolve(name)?;
        let lambda = self.src.head_form(e).is_some_and(|(h, _)| h == Head::Fn);
        if lambda && !matches!(var, Var::Global) && self.bound.get(&target) == Some(&1) {
            self.pending_me = Some(name);
        }
        match var {
            Var::Local(r) if self.writes_last(e) => self.expr(e, Dst::Reg(r))?,
            // A closure reads nothing as it is made: it goes straight into the local.
            Var::Local(r) if let Some(f) = self.as_fn(e) => self.lambda_into(self.sym(name)?, f, r)?,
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
                self.global(Op::SetGlobal, t, self.sym(name)?)?;
            }
        }
        self.pending_me = None;
        self.restore(m);
        self.nil(dst)?;
        Ok(())
    }
}
