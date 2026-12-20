//! Multiple values as Rust: varargs are the function's `va: &[Value]`; a multi-valued return
//! hands its first value back as the Rust result and leaves all of them in `k.res`
//! (`rt::Results`), which the consumers of all values (`call*`, `return*`, `list*`,
//! `let-values`, `set-values!`) read at once. The semantics are the bytecode compiler's
//! (the QuenchCode emitter's rule): only the last operand of a starred form passes all its values.

use ql::block::Ref;
use crate::dev::codegen::emit::{Emit, R, VARARGS};
use crate::dev::codegen::ops::{res, slice};
use crate::dev::codegen::tokens::{T, block, call, ident, let_, rt, t, tried, value};

/// `{ let r = e; return Ok(r); }`.
fn ret(e: T) -> T {
    t().brace(let_("r", e).id("return").add(call(&["Ok"], [ident("r")])).p(";"))
}

/// `rt::fill::<n>(&k.res, &[fixed...], last)`: the first `n` values.
fn fill(n: usize, fixed: Vec<T>, last: T) -> T {
    t().path(&["rt", "fill"]).p("::").p("<").usize(n).p(">").paren(t().commas([res(), slice(fixed), last]))
}

/// `xs[i]`.
fn item(xs: &str, i: usize) -> T {
    ident(xs).bracket(t().usize(i))
}

impl<'f> Emit<'f> {
    fn is_varargs(&self, e: Ref) -> bool {
        matches!(self.src.form(e), Some((VARARGS, [])))
    }

    /// The multiple-value forms; `None` for any other head.
    pub fn values_form(&mut self, h: &str, args: &'f [Ref], tail: bool, all: bool) -> R<Option<T>> {
        Ok(Some(match (h, args) {
            ("...", []) => self.varargs(all)?,
            ("nargs", []) => self.vararg_view(None)?,
            ("get-va", &[i]) => self.vararg_view(Some(i))?,
            ("va-from", &[i]) => self.va_from(i)?,
            ("return", _) => self.return_(args)?,
            ("return*", _) => self.return_star(args)?,
            ("call*", &[head, ref rest @ ..]) => self.call_star(head, rest, all)?,
            ("list*", _) => self.list_star(args)?,
            ("let-values", &[binding, ref body @ ..]) => self.let_values(self.list(binding)?, body, tail)?,
            ("set-values!", &[names, e]) => self.set_values(self.list(names)?, e)?,
            _ => return Ok(None),
        }))
    }

    fn varargs(&mut self, all: bool) -> R<T> {
        if !self.cur().vararg {
            return Err("qc native: (...) outside a vararg function".into());
        }
        Ok(match all {
            true => call(&["rt", "set"], [res(), ident("va")]),
            false => call(&["rt", "arg"], [ident("va"), t().usize(0)]),
        })
    }

    /// `(nargs)`, the count of the varargs, or `(get-va i)`, vararg `i` (0-based, nil past the
    /// end): read in place, allocation-free. Native code only.
    fn vararg_view(&mut self, i: Option<Ref>) -> R<T> {
        if !self.cur().vararg {
            return Err("qc native: (nargs) and (get-va i) need a vararg function".into());
        }
        let Some(i) = i else { return Ok(call(&["Value", "int"], [ident("va").p(".").id("len").paren(t()).id("as").id("i64")])) };
        let e = self.expr(i, false)?;
        let (stmts, n) = self.anf(vec![e]);
        Ok(block(stmts, call(&["rt", "arg"], [ident("va"), n[0].clone().p(".").id("as_int").paren(t()).id("as").id("usize")])))
    }

    /// `(va-from i)`: the varargs from the 0-based `i` on, as all the results.
    fn va_from(&mut self, i: Ref) -> R<T> {
        if !self.cur().vararg {
            return Err("qc native: (va-from i) needs a vararg function".into());
        }
        let e = self.expr(i, false)?;
        let (stmts, n) = self.anf(vec![e]);
        let from = n[0].clone().p(".").id("as_int").paren(t()).id("as").id("usize");
        Ok(block(stmts, call(&["rt", "set"], [res(), call(&["rt", "varargs"], [ident("va"), from])])))
    }

    /// The operands: all but the last for one value each, the last for all its values.
    fn open_operands(&mut self, args: &[Ref]) -> R<(T, Vec<T>, T)> {
        let (&last, init) = args.split_last().ok_or("qc native: a starred form needs operands")?;
        let mut exprs = init.iter().map(|&a| self.expr(a, false)).collect::<R<Vec<_>>>()?;
        exprs.push(self.expr_all(last)?);
        let (stmts, mut names) = self.anf(exprs);
        let last = names.pop().expect("pushed above");
        Ok((stmts, names, last))
    }

    /// `(return e...)`: no value, one value or a tail call, or several values.
    fn return_(&mut self, args: &[Ref]) -> R<T> {
        Ok(ret(match *args {
            [e] => self.expr_in(e, true, true)?,
            _ => {
                let exprs = args.iter().map(|&a| self.expr(a, false)).collect::<R<Vec<_>>>()?;
                let (stmts, names) = self.anf(exprs);
                block(stmts, call(&["rt", "set"], [res(), slice(names)]))
            }
        }))
    }

    /// `(return* e...)`: as `return`, with all of the last operand's values.
    fn return_star(&mut self, args: &[Ref]) -> R<T> {
        match *args {
            [] => Ok(ret(value("NIL"))),
            [e] if !self.is_varargs(e) => Ok(ret(self.expr_in(e, true, true)?)),
            _ => {
                let (stmts, fixed, last) = self.open_operands(args)?;
                Ok(ret(block(stmts, call(&["rt", "set_with"], [res(), slice(fixed), last]))))
            }
        }
    }

    /// `(call* f a... e)`: `f` called with the `a`s and all of `e`'s values.
    fn call_star(&mut self, head: Ref, args: &[Ref], all: bool) -> R<T> {
        if args.is_empty() {
            return self.call(head, args, false, all);
        }
        let known = self.src.sym(head).filter(|h| !self.bound(h)).and_then(|h| self.facts.functions.get(h).copied());
        let xs = self.fresh("xs");
        if let Some((l, arity)) = known {
            let (stmts, fixed, last) = self.open_operands(args)?;
            let passed = (0..arity).map(|i| item(&xs, i));
            let direct = tried(call(&[&crate::dev::codegen::emit::fn_name(l)], [ident("vm"), ident("k"), value("NIL")].into_iter().chain(passed)));
            return Ok(self.single(all, block(stmts.add(let_(&xs, fill(arity, fixed, last))), direct)));
        }
        let f = self.expr(head, false)?;
        let (s0, f) = self.anf(vec![f]);
        let (stmts, fixed, last) = self.open_operands(args)?;
        let gather = let_(&xs, call(&["rt", "gather"], [res(), slice(fixed), last]));
        let code = self.dynamic_call(f[0].clone(), t().p("&").id(&xs), all);
        Ok(block(s0.add(stmts).add(gather), code))
    }

    /// `(list* a... e)`: the list of the `a`s and all of `e`'s values.
    fn list_star(&mut self, args: &[Ref]) -> R<T> {
        if args.is_empty() {
            return Ok(rt("list", [slice(Vec::new())]));
        }
        let (stmts, fixed, last) = self.open_operands(args)?;
        Ok(block(stmts, rt("list_all", [res(), slice(fixed), last])))
    }

    /// `e`'s first `n` values in the fresh local array it returns the name of.
    fn first_values(&mut self, e: Ref, n: usize) -> R<(T, String)> {
        let x = self.expr_all(e)?;
        let (stmts, names) = self.anf(vec![x]);
        let xs = self.fresh("xs");
        Ok((stmts.add(let_(&xs, fill(n, Vec::new(), names[0].clone()))), xs))
    }

    /// `(let-values ((names...) e) body...)`.
    fn let_values(&mut self, binding: &[Ref], body: &[Ref], tail: bool) -> R<T> {
        let (Some(names), &[_, e]) = (binding.first().and_then(|&n| self.src.list(n)), binding) else {
            return Err("qc native: a let-values binding is ((names...) e)".into());
        };
        let (mut stmts, xs) = self.first_values(e, names.len())?;
        let mark = self.scope_mark();
        for (i, &name) in names.iter().enumerate() {
            stmts = stmts.add(self.declare(name, item(&xs, i)));
        }
        let body = self.body(body, tail)?;
        self.scope_reset(mark);
        Ok(block(stmts, body))
    }

    /// `(set-values! (names...) e)`: nil.
    fn set_values(&mut self, names: &[Ref], e: Ref) -> R<T> {
        let (mut stmts, xs) = self.first_values(e, names.len())?;
        for (i, &name) in names.iter().enumerate() {
            let name = self.sym(name)?;
            stmts = stmts.add(match self.lookup(name)? {
                Some((b, _)) => self.write(b, item(&xs, i))?,
                None => self.store_global(name, item(&xs, i))?,
            });
        }
        Ok(block(stmts, value("NIL")))
    }
}
