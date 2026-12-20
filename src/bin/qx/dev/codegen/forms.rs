//! Expressions and special forms as Rust: a `let` is Rust locals, an `if` a Rust `if`, a `while`
//! a labelled Rust loop, a `fn` a Rust function plus a flat closure when it is used as a value.

use ql::block::{Atom, Head, Ref};
use crate::dev::codegen::emit::{Emit, R};
use crate::dev::codegen::emit::as_fn;
use crate::dev::codegen::tokens::{T, block, ident, rt, t, tried, value};

/// The generic for's iterator operands: function, state and control.
const ITERATOR: usize = 3;

/// A labelled block `'name: { body }`, whose `break 'name value` leaves it with a value.
fn labelled_block(name: &str, body: T) -> T {
    t().label(name).p(":").brace(body)
}

/// `let _ = e;`: an expression run for its effect.
fn effect(e: T) -> T {
    t().id("let").id("_").p("=").add(e).p(";")
}

impl<'f> Emit<'f> {
    pub fn sym(&self, r: Ref) -> R<&'f str> {
        self.src.sym(r).ok_or_else(|| format!("qc native: expected a name, found {r:?}"))
    }

    pub fn list(&self, r: Ref) -> R<&'f [Ref]> {
        self.src.list(r).ok_or_else(|| format!("qc native: expected a list, found {r:?}"))
    }

    /// A sequence: every form for its effect, the last for its value.
    pub fn body(&mut self, forms: &[Ref], tail: bool) -> R<T> {
        if self.has_labels(forms) {
            return self.labelled(forms, tail);
        }
        self.straight(forms, tail)
    }

    /// A sequence without labels.
    pub fn straight(&mut self, forms: &[Ref], tail: bool) -> R<T> {
        let Some((&last, init)) = forms.split_last() else { return Ok(value("NIL")) };
        let mut stmts = t();
        for &f in init {
            stmts = stmts.add(effect(self.expr(f, false)?));
        }
        Ok(block(stmts, self.expr(last, tail)?))
    }

    /// Forms run for their effect: statements.
    pub fn effects(&mut self, forms: &[Ref]) -> R<T> {
        if self.has_labels(forms) {
            return Ok(effect(self.labelled(forms, false)?));
        }
        let mut stmts = t();
        for &f in forms {
            stmts = stmts.add(effect(self.expr(f, false)?));
        }
        Ok(stmts)
    }

    pub fn expr(&mut self, e: Ref, tail: bool) -> R<T> {
        self.expr_in(e, tail, tail)
    }

    /// `e` for a consumer of all its values: its first, the rest in `k.res`.
    pub fn expr_all(&mut self, e: Ref) -> R<T> {
        self.expr_in(e, false, true)
    }

    /// `e`, in tail position (`tail`) or for all its values (`all`).
    pub fn expr_in(&mut self, e: Ref, tail: bool, all: bool) -> R<T> {
        let src = self.src;
        match src.atom(e) {
            // The symbol `nil`: the source form of nil.
            _ if e == Ref::head(Head::Nil) => Ok(value("NIL")),
            Atom::Sym(_) => self.variable(self.sym(e)?),
            Atom::Node(n) => match src.items(n).split_first() {
                None => Err("qc native: () is not an expression".into()),
                Some((&head, args)) => match src.sym(head).filter(|h| !self.bound(h)) {
                    Some(h) => match self.special(h, args, tail, all)? {
                        Some(code) => Ok(code),
                        None => self.call(head, args, tail, all),
                    },
                    None => self.call(head, args, tail, all),
                },
            },
            _ => Ok(self.atom(e)),
        }
    }

    fn variable(&mut self, name: &str) -> R<T> {
        if let Some((b, _)) = self.lookup(name)? {
            return self.read(b);
        }
        if let Some(&lit) = self.facts.literals.get(name) {
            return self.expr(lit, false);
        }
        if let Some(slot) = self.global_slot(name) {
            return Ok(slot);
        }
        if let Some(row) = ql::qc::kernel_gen::ROWS.iter().position(|(n, _)| *n == name) {
            return self.inline("GetKernel", vec![("b", t().usize(row))]);
        }
        let (key, site) = self.field(name.as_bytes());
        self.inline("GetGlobal", vec![("b", key), ("d", site)])
    }

    /// The program's global `name`: its pinned slot, `vm.pinned_slot(k.g + i)`.
    fn global_slot(&self, name: &str) -> Option<T> {
        let i = *self.facts.globals.get(name)?;
        let index = t().id("k").p(".").id("g").p("+").usize(i);
        Some(t().paren(t().p("*").id("vm").p(".").id("pinned_slot").paren(index)))
    }

    /// Stores `v` into global `name`: the program's slot, or the VM's global table.
    pub fn store_global(&mut self, name: &str, v: T) -> R<T> {
        Ok(match self.global_slot(name) {
            Some(slot) => slot.p("=").add(v).p(";"),
            None => {
                let (key, site) = self.field(name.as_bytes());
                self.inline("SetGlobal", vec![("b", key), ("a", v), ("d", site)])?.p(";")
            }
        })
    }

    fn special(&mut self, h: &str, args: &'f [Ref], tail: bool, all: bool) -> R<Option<T>> {
        Ok(Some(match (h, args) {
            ("quote", &[d]) => self.atom(d),
            ("define", &[target, ref rest @ ..]) => self.define(target, rest)?,
            ("defnative", &[target, ref rest @ ..]) => self.define(target, rest)?,
            ("native-fn", &[n]) => {
                let name = self.src.sym(n).ok_or("qc native: (native-fn name) needs a native's name")?;
                rt("native", [t().path(&[&crate::dev::codegen::program::native_name(name)])])
            }
            ("fn", &[params, ref body @ ..]) => {
                let l = self.function(None, self.list(params)?, body)?;
                self.closure(l)?
            }
            ("let", &[bindings, ref body @ ..]) => self.let_(self.list(bindings)?, body, tail)?,
            ("if", &[c, a, ref rest @ ..]) if rest.len() <= 1 => self.if_(c, a, rest.first().copied(), tail)?,
            ("cond", clauses) => self.cond(clauses, tail)?,
            ("and", operands) => self.logic(true, operands, tail)?,
            ("or", operands) => self.logic(false, operands, tail)?,
            ("do", forms) => self.body(forms, tail)?,
            // Native code reports no source lines: `(at line e)` is `e`.
            ("at", &[line, e]) if matches!(self.src.atom(line), Atom::Int(_)) => self.expr_in(e, tail, all)?,
            ("set!", &[name, v]) => self.set(self.sym(name)?, v)?,
            ("while", &[c, ref body @ ..]) => self.while_(c, body)?,
            ("for", &[header, ref body @ ..]) => self.for_(self.list(header)?, body)?,
            ("forin", &[names, triple, ref body @ ..]) => self.forin(self.list(names)?, self.list(triple)?, body)?,
            ("break", []) => self.break_()?,
            ("send", &[obj, name, ref rest @ ..]) => self.send(obj, name, rest, all)?,
            ("goto", &[name]) => self.goto(self.sym(name)?)?,
            _ => match self.values_form(h, args, tail, all)? {
                Some(code) => code,
                None => return self.operator(h, args),
            },
        }))
    }

    /// The flat closure of function `l`: its index and the cells or values it captures.
    pub fn closure(&mut self, l: usize) -> R<T> {
        let caps = self.facts.captured(l).to_vec();
        let raws = caps.into_iter().map(|b| self.raw(b)).collect::<R<Vec<_>>>()?;
        let (stmts, names) = self.anf(raws);
        let meta = t().id("k").p(".").id("meta");
        Ok(block(stmts, rt("closure", [meta, t().usize(l), t().p("&").bracket(t().commas(names))])))
    }

    fn define(&mut self, target: Ref, rest: &'f [Ref]) -> R<T> {
        let (name, made) = match (self.src.list(target), rest) {
            (Some(sig), body) => {
                let (&name, params) = sig.split_first().ok_or("qc native: (define ()) needs a name")?;
                (self.sym(name)?, Some((params, body)))
            }
            (None, &[v]) => (self.sym(target)?, as_fn(self.src, v)),
            _ => return Err("qc native: (define name value)".into()),
        };
        let v = match made {
            Some((params, body)) => {
                let fixed = self.facts.functions.get(name).is_some_and(|&(l, _)| l == self.next_lambda());
                let l = self.function(fixed.then_some(name), params, body)?;
                if self.native_names.iter().any(|n| n == name) {
                    let (fixed, vararg) = crate::dev::codegen::emit::params_of(self.src, params);
                    self.natives.push(crate::dev::codegen::emit::Native { name: name.to_string(), lambda: l, params: fixed.len(), vararg });
                }
                self.closure(l)?
            }
            None => self.expr(rest[0], false)?,
        };
        let (stmts, names) = self.anf(vec![v]);
        let store = self.store_global(name, names[0].clone())?;
        Ok(block(stmts.add(store), value("NIL")))
    }

    fn let_(&mut self, bindings: &'f [Ref], body: &'f [Ref], tail: bool) -> R<T> {
        let mark = self.scope_mark();
        let mut stmts = t();
        for &binding in bindings {
            let Some(&[name, init]) = self.src.list(binding) else { return Err("qc native: a let binding is (name expr)".into()) };
            match as_fn(self.src, init) {
                Some((params, fbody)) => {
                    let b = self.next_binding();
                    stmts = stmts.add(self.declare(name, value("NIL")));
                    let l = self.function(None, params, fbody)?;
                    let clo = self.closure(l)?;
                    let (s, n) = self.anf(vec![clo]);
                    stmts = stmts.add(s).add(self.write(b, n[0].clone())?);
                }
                None => {
                    let e = self.expr(init, false)?;
                    let (s, n) = self.anf(vec![e]);
                    stmts = stmts.add(s).add(self.declare(name, n[0].clone()));
                }
            }
        }
        let body = self.body(body, tail)?;
        self.scope_reset(mark);
        Ok(block(stmts, body))
    }

    fn if_(&mut self, c: Ref, a: Ref, b: Option<Ref>, tail: bool) -> R<T> {
        let test = self.test(c)?;
        let a = self.expr(a, tail)?;
        let b = match b {
            Some(b) => self.expr(b, tail)?,
            None => value("NIL"),
        };
        Ok(t().brace(t().id("if").paren(test).brace(a).id("else").brace(b)))
    }

    /// `cond`: each clause's `if` leaves the labelled block with its body's value; the `else` clause
    /// (or NIL) is the block's value otherwise. The clauses are flat, not nested in `else`s: rustfmt
    /// takes time exponential in the depth of nested blocks.
    fn cond(&mut self, clauses: &'f [Ref], tail: bool) -> R<T> {
        let lp = self.fresh("cond");
        let mut arms = t();
        let mut other = value("NIL");
        for &clause in clauses {
            let (&test, body) = self.list(clause)?.split_first().ok_or("qc native: an empty cond clause")?;
            if self.src.sym(test) == Some("else") {
                other = self.body(body, tail)?;
                break;
            }
            let test = self.test(test)?;
            let then = self.body(body, tail)?;
            arms = arms.add(t().id("if").paren(test).brace(t().id("break").label(&lp).add(then)));
        }
        Ok(labelled_block(&lp, arms.add(other)))
    }

    /// `and` (`all`) or `or` for a value: the first operand that decides, else the last. Each operand
    /// leaves the labelled block when it decides; rustfmt takes time exponential in nesting depth,
    /// so the operands are a flat sequence.
    fn logic(&mut self, all: bool, operands: &[Ref], tail: bool) -> R<T> {
        let Some((&last, init)) = operands.split_last() else { return Ok(value(if all { "TRUE" } else { "FALSE" })) };
        let lp = self.fresh("logic");
        let mut stmts = t();
        for &operand in init {
            let x = self.expr(operand, false)?;
            let (s, n) = self.anf(vec![x]);
            let truthy = n[0].clone().p(".").id("truthy").paren(t());
            let decides = if all { t().p("!").add(truthy) } else { truthy };
            stmts = stmts.add(s).add(t().id("if").add(decides).brace(t().id("break").label(&lp).add(n[0].clone())));
        }
        let last = self.expr(last, tail)?;
        Ok(labelled_block(&lp, stmts.add(last)))
    }

    fn set(&mut self, name: &str, v: Ref) -> R<T> {
        let e = self.expr(v, false)?;
        let (stmts, n) = self.anf(vec![e]);
        let store = match self.lookup(name)? {
            Some((b, _)) => self.write(b, n[0].clone())?,
            None => self.store_global(name, n[0].clone())?,
        };
        Ok(block(stmts.add(store), value("NIL")))
    }

    /// A labelled loop whose `break` leaves it: `head` is `while (test)` or `while let ...`.
    fn looped(&mut self, head: T, before: T, body: impl FnOnce(&mut Self) -> R<T>) -> R<T> {
        let label = self.fresh("w");
        self.cur().loops.push(label.clone());
        let body = body(self)?;
        self.cur().loops.pop();
        Ok(block(before.label(&label).p(":").add(head).brace(body), value("NIL")))
    }

    fn while_(&mut self, c: Ref, body: &'f [Ref]) -> R<T> {
        let head = match c {
            Ref::TRUE => t().id("loop"),
            _ => t().id("while").paren(self.test(c)?),
        };
        self.looped(head, t(), |s| s.effects(body))
    }

    /// `(forin (names...) (f [s [ctl]]) body...)`: Lua's generic for.
    fn forin(&mut self, names: &'f [Ref], triple: &'f [Ref], body: &'f [Ref]) -> R<T> {
        if names.is_empty() || !(1..=ITERATOR).contains(&triple.len()) {
            return Err("qc native: (forin (names...) (f [s [ctl]]) body...)".into());
        }
        let mut exprs = triple.iter().map(|&e| self.expr(e, false)).collect::<R<Vec<_>>>()?;
        exprs.resize(ITERATOR, value("NIL"));
        let (stmts, n) = self.anf(exprs);
        let it = self.fresh("it");
        let new = t().path(&["rt", "ForIn"]).p("::").p("<").usize(names.len()).p(">").p("::").id("new").paren(t().commas(n));
        let before = stmts.add(crate::dev::codegen::tokens::let_mut(&it, new));
        let xs = self.fresh("xs");
        let step = tried(t().id(&it).p(".").id("step").paren(ident("vm")));
        let head = t().id("while").id("let").id("Some").paren(ident(&xs)).p("=").add(step);
        let mark = self.scope_mark();
        let out = self.looped(head, before, |s| {
            let mut decls = t();
            for (i, &name) in names.iter().enumerate() {
                decls = decls.add(s.declare(name, ident(&xs).bracket(t().usize(i))));
            }
            Ok(decls.add(s.effects(body)?))
        });
        self.scope_reset(mark);
        out
    }

    /// `(for (i start limit [step]) body...)`: Lua's numeric for.
    fn for_(&mut self, header: &'f [Ref], body: &'f [Ref]) -> R<T> {
        let (&var, bounds) = header.split_first().ok_or("qc native: (for (i start limit) ...)")?;
        let mut exprs = bounds.iter().map(|&b| self.expr(b, false)).collect::<R<Vec<_>>>()?;
        if exprs.len() == 2 {
            exprs.push(crate::dev::codegen::tokens::call(&["Value", "int"], [t().int(1)]));
        }
        let (stmts, n) = self.anf(exprs);
        let it = self.fresh("it");
        let before = stmts.add(crate::dev::codegen::tokens::let_mut(&it, tried(crate::dev::codegen::tokens::call(&["rt", "ForLoop", "new"], std::iter::once(ident("vm")).chain(n)))));
        let x = self.fresh("x");
        let head = t().id("while").id("let").id("Some").paren(ident(&x)).p("=").id(&it).p(".").id("next").paren(t());
        let mark = self.scope_mark();
        let out = self.looped(head, before, |s| {
            let decl = s.declare(var, ident(&x));
            Ok(decl.add(s.effects(body)?))
        });
        self.scope_reset(mark);
        out
    }

    fn break_(&mut self) -> R<T> {
        let label = self.cur().loops.last().cloned().ok_or("qc native: (break) outside a loop")?;
        Ok(t().brace(t().id("break").label(&label).p(";")))
    }
}
