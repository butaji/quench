//! One op's Block printed as its handler: `extern "rust-preserve-none" fn h_<Op>(vm, pc, base) ->
//! Status`, the fast path in registers, ending in a tail call (`dispatch!`, `become`). Each `(rt
//! B...)` becomes a `#[cold]` handler the fast path tail-calls, so the fast path makes no call.
//!
//! Forms: `(seq B...)`, `(if GUARD THEN [ELSE])`, `(or GUARD ELSE)` (= `(if GUARD (seq) ELSE)`),
//! `(rt B...)` and `(prim NAME ARG...)`; a Block that falls through continues at the next cell.
//! A nested prim (`val` or `test`) is an operand.
//! Leaves: `(r X [OFF])` register, `(p X [OFF])` register address, `(k X)` the cell's constant,
//! `(i X)` signed immediate, `(n X)` unsigned field, `(s d)` site, `(j d)` jump target, `(t N)`
//! temporary, `vm`, `base`, `next` (the next cell), `cell` (this cell, which a fill may specialize), integers and Rust paths (`Arith::Add`).
//!
//! The resume point is derived, not written: it is saved on a path just before the first prim
//! whose kind needs it (`try`, `try-act`, `sync`), and a `frame` prim records it itself. A guard
//! repeated on one path is an error: a fact is checked once.

use proc_macro::Literal;

use super::{Kind, Program};
use crate::block::{Atom, Ref};
use crate::emit::R;
use crate::tokens::{T, t};

/// What a Block leaves behind on its path.
#[derive(Clone, Copy)]
struct Flow {
    /// It ends the handler (every path dispatches, returns or raises).
    ends: bool,
    /// The resume point is saved.
    saved: bool,
}

pub struct Printer<'p> {
    program: &'p Program,
    /// The handler's name: the op, or `OP:FACT` for a variant specialized to a fact.
    name: &'p str,
    /// The op it runs.
    op: &'p str,
    colds: Vec<T>,
    /// Hoisted operands so far (ANF: no expression borrows `vm` while another holds it).
    fresh: usize,
    /// The guards proved on the path being printed.
    proved: Vec<Ref>,
}

/// Collects the operand leaves `(KIND FIELD ...)` of `b` (kind k, j, s ...).
pub fn leaves(p: &Program, b: Ref, out: &mut Vec<(String, String)>) {
    let Some(items) = p.b.list(b) else { return };
    if let [kind, field, ..] = *items
        && let (Some(kind), Some(field)) = (p.b.sym(kind), p.b.sym(field))
        && kind.len() == 1
    {
        out.push((kind.to_string(), field.to_string()));
    }
    items.iter().for_each(|&i| leaves(p, i, out));
}

/// The temporaries `(t N)` a handler's own body binds (not its `rt` handlers').
pub fn temps(p: &Program, b: Ref, out: &mut std::collections::BTreeSet<i64>) {
    let Some(items) = p.b.list(b) else { return };
    match p.b.form(b) {
        Some(("t", &[n])) => _ = p.int(n).map(|n| out.insert(n)),
        Some(("rt", _)) => {}
        _ => items.iter().for_each(|&i| temps(p, i, out)),
    }
}

/// `h_<Op>`, or `h_<Op>_<Fact>` for a variant.
pub fn handler_name(name: &str) -> String {
    format!("h_{}", name.replace(':', "_"))
}

pub fn temp(n: i64) -> String {
    format!("t_{n}")
}

fn status(s: &str) -> T {
    t().path(&["Status", s])
}

/// `dispatch!(vm, PC, BASE);`
fn dispatch(pc: T, base: T) -> T {
    t().id("dispatch").p("!").paren(t().id("vm").p(",").add(pc).p(",").add(base)).p(";")
}

fn next_cell() -> T {
    t().id("unsafe").brace(t().id("pc").p(".").id("add").paren(t().id("NEXT")))
}

pub fn path(p: &str) -> T {
    t().path(&p.split("::").collect::<Vec<_>>())
}

/// `i.F()` + OFF for a field leaf `(_ F [OFF])`.
fn field(p: &Program, items: &[Ref], signed: bool) -> R<T> {
    let f = p.sym(items[1])?;
    let f = if signed { format!("s{f}") } else { f.to_string() };
    let read = t().id("i").p(".").id(&f).paren(t());
    Ok(match items.get(2).map(|&o| p.b.atom(o)) {
        Some(Atom::Int(off)) => read.p("+").lit(Literal::usize_unsuffixed(off as usize)),
        _ => read,
    })
}

impl<'p> Printer<'p> {
    pub fn new(program: &'p Program, name: &'p str) -> Printer<'p> {
        let op = name.split(':').next().unwrap_or(name);
        Printer { program, name, op, colds: Vec::new(), fresh: 0, proved: Vec::new() }
    }

    /// The op's handler and its cold handlers.
    pub fn op(mut self, body: Ref) -> R<T> {
        let hot = self.handler(&handler_name(self.name), &[body], false)?;
        Ok(self.colds.into_iter().fold(hot, T::add))
    }

    /// The handler running the Blocks `body` in sequence.
    fn handler(&mut self, name: &str, body: &[Ref], cold: bool) -> R<T> {
        let mut ts = std::collections::BTreeSet::new();
        body.iter().for_each(|&b| temps(self.program, b, &mut ts));
        let decls = ts.into_iter().fold(t(), |acc, n| acc.id("let").id(&temp(n)).p(";"));
        let (code, flow) = self.seq(body, false)?;
        let code = if flow.ends { code } else { code.add(dispatch(next_cell(), t().id("base"))) };
        let lints = t().id("non_snake_case").p(",").id("unused_variables").p(",").id("unused_unsafe").p(",").id("dead_code").p(",").id("clippy").p("::").id("all");
        let mut attrs = t().p("#").bracket(t().id("allow").paren(lints));
        if cold {
            attrs = attrs.p("#").bracket(t().id("cold")).p("#").bracket(t().id("inline").paren(t().id("never")));
        }
        let params = t().id("vm").p(":").p("&").id("mut").id("Vm").p(",").id("pc").p(":").p("*").id("const").id("u64").p(",").id("base").p(":").p("*").id("mut").id("Value");
        let head = t().id("const").id("OP").p(":").id("Op").p("=").path(&["Op", self.op]).p(";");
        let head = head.id("const").id("NEXT").p(":").id("usize").p("=").id("words").paren(t().id("OP")).p(";");
        let head = head.id("let").id("i").p("=").id("I").paren(t().id("pc")).p(";");
        let sig = t().id("pub").paren(t().id("crate")).id("extern").lit(Literal::string("rust-preserve-none")).id("fn").id(name);
        Ok(attrs.add(sig).paren(params).p("->").id("Status").brace(head.add(decls).add(code)))
    }

    fn block(&mut self, b: Ref, saved: bool) -> R<(T, Flow)> {
        let items = self.program.list(b)?;
        match self.program.sym(items[0])? {
            "seq" => self.seq(&items[1..], saved),
            "if" => self.guarded(items[1], items.get(2).copied(), items.get(3).copied(), saved),
            "or" => self.guarded(items[1], None, items.get(2).copied(), saved),
            "rt" => self.cold(&items[1..], saved),
            "prim" => self.prim(&items[1..], saved),
            other => Err(format!("qc_ops!: {}: unknown Block form {other}", self.op)),
        }
    }

    fn seq(&mut self, bs: &[Ref], mut saved: bool) -> R<(T, Flow)> {
        let mut code = t();
        for (n, &b) in bs.iter().enumerate() {
            let (c, flow) = self.block(b, saved)?;
            code = code.add(c);
            saved = flow.saved;
            if flow.ends {
                if n + 1 < bs.len() {
                    return Err(format!("qc_ops!: {}: a Block after the handler ended", self.op));
                }
                return Ok((code, flow));
            }
        }
        Ok((code, Flow { ends: false, saved }))
    }

    /// A branch Block under the guards proved so far (its own guards end with it).
    fn arm(&mut self, b: Option<Ref>, saved: bool) -> R<(T, Flow)> {
        let depth = self.proved.len();
        let r = match b {
            Some(b) => self.block(b, saved),
            None => Ok((t(), Flow { ends: false, saved })),
        };
        self.proved.truncate(depth);
        r
    }

    /// `(if GUARD THEN ELSE)`: an `opt` guard binds its destination on success, a `test` guard
    /// only branches.
    fn guarded(&mut self, guard: Ref, then: Option<Ref>, other: Option<Ref>, saved: bool) -> R<(T, Flow)> {
        let p = self.program;
        if self.proved.iter().any(|&g| p.b.same(g, guard)) {
            return Err(format!("qc_ops!: {}: guard {} checked twice on one path", self.op, p.text(guard)));
        }
        let g = p.list(guard)?;
        if p.sym(g[0])? != "prim" {
            return Err(format!("qc_ops!: {}: a guard is a prim, got {}", self.op, p.text(guard)));
        }
        let (kind, f) = self.callee(g[1])?;
        let (dst, ins) = if kind == Kind::Opt { (Some(g[2]), &g[3..]) } else { (None, &g[2..]) };
        let (pre, call) = self.call(&f, ins)?;
        self.proved.push(guard);
        let (then_code, tf) = self.arm(then, saved)?;
        self.proved.pop();
        let (else_code, ef) = self.arm(other, saved)?;
        let code = match (kind, dst) {
            (Kind::Opt, Some(dst)) => {
                let some = t().id("Some").paren(t().id("v")).p("=>").brace(self.store(dst, t().id("v"))?.add(then_code));
                let none = t().id("None").p("=>").brace(else_code);
                t().id("match").add(call).brace(some.add(none))
            }
            (Kind::Test, _) => t().id("if").add(call).brace(then_code).id("else").brace(else_code),
            _ => return Err(format!("qc_ops!: {}: {} is not a guard", self.op, p.text(guard))),
        };
        let saved = match (tf.ends, ef.ends) {
            (true, _) => ef.saved,
            (_, true) => tf.saved,
            _ => tf.saved && ef.saved,
        };
        Ok((pre.add(code), Flow { ends: tf.ends && ef.ends, saved }))
    }

    /// `(rt B...)`: a cold handler of its own, tail-called.
    fn cold(&mut self, bs: &[Ref], _saved: bool) -> R<(T, Flow)> {
        let name = format!("{}_slow{}", handler_name(self.name), self.colds.len());
        let proved = std::mem::take(&mut self.proved);
        let cold = self.handler(&name, bs, true)?;
        self.proved = proved;
        self.colds.push(cold);
        let call = t().id(&name).paren(t().id("vm").p(",").id("pc").p(",").id("base"));
        Ok((t().id("become").add(call).p(";"), Flow { ends: true, saved: true }))
    }

    /// A prim's kind and what its use calls: its Rust function, or for an `end` its name.
    fn callee(&self, name: Ref) -> R<(Kind, String)> {
        let name = self.program.sym(name)?;
        let p = self.program.prims.get(name).ok_or(format!("qc_ops!: {}: no prim {name}", self.op))?;
        Ok((p.kind, if p.kind == Kind::End { name } else { &p.path }.to_string()))
    }

    /// `vm.save(next);` unless the path saved it.
    fn save(saved: bool) -> T {
        if saved { t() } else { t().id("vm").p(".").id("save").paren(next_cell()).p(";") }
    }

    fn prim(&mut self, items: &[Ref], saved: bool) -> R<(T, Flow)> {
        let (kind, f) = self.callee(items[0])?;
        let args = &items[1..];
        let go = |code: T, saved| Ok((code, Flow { ends: false, saved }));
        let fail = t().id("Err").paren(t().paren(t())).p("=>").id("return").add(status("Error"));
        let tried = |call: T| t().id("match").add(call).brace(t().id("Ok").paren(t().id("v")).p("=>").id("v").p(",").add(fail.clone()).p(","));
        match kind {
            Kind::Val => {
                let (pre, call) = self.call(&f, &args[1..])?;
                go(pre.add(self.store(args[0], call)?), saved)
            }
            Kind::Act | Kind::Sync => {
                let (pre, call) = self.call(&f, args)?;
                let save = if kind == Kind::Sync { Self::save(saved) } else { t() };
                go(save.add(pre).add(call).p(";"), saved || kind == Kind::Sync)
            }
            Kind::Try | Kind::Frame => {
                let (pre, call) = self.call(&f, &args[1..])?;
                let save = if kind == Kind::Try { Self::save(saved) } else { t() };
                go(save.add(pre).add(self.store(args[0], tried(call))?), true)
            }
            Kind::TryAct => {
                let (pre, call) = self.call(&f, args)?;
                go(Self::save(saved).add(pre).add(tried(call)).p(";"), true)
            }
            Kind::End => self.end(&f, args).map(|code| (code, Flow { ends: true, saved })),
            Kind::Opt | Kind::Test => Err(format!("qc_ops!: {}: guard {} outside if", self.op, self.program.sym(items[0])?)),
        }
    }

    /// `goto PC`, `enter NEXT` (a (pc, base) pair) and `done`.
    fn end(&mut self, name: &str, args: &[Ref]) -> R<T> {
        match name {
            "goto" => {
                let (pre, pc) = self.operand(args[0])?;
                Ok(pre.add(dispatch(pc, t().id("base"))))
            }
            "enter" => {
                let (pre, to) = self.operand(args[0])?;
                let part = |n: usize| to.clone().p(".").lit(Literal::usize_unsuffixed(n));
                Ok(pre.add(dispatch(part(0), part(1))))
            }
            "done" => Ok(t().id("return").add(status("Done")).p(";")),
            other => Err(format!("qc_ops!: {}: unknown end {other}", self.op)),
        }
    }

    /// The store of `v` to a destination leaf: a temporary or a register.
    fn store(&self, dst: Ref, v: T) -> R<T> {
        let p = self.program;
        let items = p.list(dst)?;
        match p.sym(items[0])? {
            "t" => Ok(t().id(&temp(p.int(items[1])?)).p("=").add(v).p(";")),
            "r" => Ok(t().id("set").paren(t().id("base").p(",").add(field(p, items, false)?).p(",").add(v)).p(";")),
            other => Err(format!("qc_ops!: {}: {other} is not a destination", self.op)),
        }
    }

    /// `f(args...)` after the statements that bind its hoisted operands.
    fn call(&mut self, f: &str, args: &[Ref]) -> R<(T, T)> {
        let (mut pre, mut exprs) = (t(), Vec::new());
        for &a in args {
            let (p, e) = self.operand(a)?;
            pre = pre.add(p);
            exprs.push(e);
        }
        Ok((pre, path(f).paren(t().commas(exprs))))
    }

    /// An operand: a leaf, or a nested value prim bound to a fresh local first.
    fn operand(&mut self, a: Ref) -> R<(T, T)> {
        let p = self.program;
        let Some(items) = p.b.list(a) else { return Ok((t(), atom(p, a)?)) };
        if p.sym(items[0])? != "prim" {
            return Ok((t(), leaf(p, items)?));
        }
        let (kind, f) = self.callee(items[1])?;
        if !matches!(kind, Kind::Val | Kind::Test) {
            return Err(format!("qc_ops!: {}: a nested prim is a value or a test, got {}", self.op, p.text(a)));
        }
        let (pre, call) = self.call(&f, &items[2..])?;
        let name = format!("e_{}", self.fresh);
        self.fresh += 1;
        Ok((pre.id("let").id(&name).p("=").add(call).p(";"), t().id(&name)))
    }
}

fn atom(p: &Program, a: Ref) -> R<T> {
    Ok(match p.b.atom(a) {
        Atom::Sym(b"next") => next_cell(),
        Atom::Sym(b"cell") => t().id("pc").p(".").id("cast_mut").paren(t()),
        Atom::Sym(_) => path(p.sym(a)?),
        Atom::Int(n) => t().lit(Literal::i64_unsuffixed(n)),
        _ => return Err(format!("qc_ops!: unknown operand {}", p.text(a))),
    })
}

fn leaf(p: &Program, items: &[Ref]) -> R<T> {
    let base = || t().id("base").p(",");
    Ok(match p.sym(items[0])? {
        "r" => t().id("reg").paren(base().add(field(p, items, false)?)),
        "p" => t().id("at").paren(base().add(field(p, items, false)?)),
        "k" => t().id("i").p(".").id("konst").paren(t().id("OP")),
        "i" => t().path(&["Value", "int"]).paren(field(p, items, true)?),
        "n" => field(p, items, false)?,
        "s" => t().id("i").p(".").id("site").paren(t()),
        "j" => t().id("i").p(".").id("target").paren(t()),
        "t" => t().id(&temp(p.int(items[1])?)),
        other => return Err(format!("qc_ops!: unknown leaf {other}")),
    })
}
