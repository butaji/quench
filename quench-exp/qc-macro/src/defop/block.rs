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

use super::{Kind, Program, list, sym};
use crate::emit::R;
use crate::tokens::{T, t};
use crate::tree::Tree;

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
    proved: Vec<Tree>,
}

/// Collects the operand leaves `(KIND FIELD ...)` of `b` (kind k, j, s ...).
pub fn leaves(b: &Tree, out: &mut Vec<(String, String)>) {
    let Tree::List(items) = b else { return };
    if let [Tree::Sym(kind), Tree::Sym(field), ..] = items.as_slice()
        && kind.len() == 1
    {
        out.push((kind.clone(), field.clone()));
    }
    items.iter().for_each(|i| leaves(i, out));
}

/// The temporaries `(t N)` a handler's own body binds (not its `rt` handlers').
pub fn temps(b: &Tree, out: &mut std::collections::BTreeSet<i64>) {
    let Tree::List(items) = b else { return };
    match items.as_slice() {
        [Tree::Sym(h), Tree::Int(n)] if h == "t" => {
            out.insert(*n);
        }
        [Tree::Sym(h), ..] if h == "rt" => {}
        _ => items.iter().for_each(|i| temps(i, out)),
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
fn field(items: &[Tree], signed: bool) -> R<T> {
    let f = sym(&items[1])?;
    let f = if signed { format!("s{f}") } else { f.to_string() };
    let read = t().id("i").p(".").id(&f).paren(t());
    Ok(match items.get(2) {
        Some(Tree::Int(off)) => read.p("+").lit(Literal::usize_unsuffixed(*off as usize)),
        _ => read,
    })
}

impl<'p> Printer<'p> {
    pub fn new(program: &'p Program, name: &'p str) -> Printer<'p> {
        let op = name.split(':').next().unwrap_or(name);
        Printer { program, name, op, colds: Vec::new(), fresh: 0, proved: Vec::new() }
    }

    /// The op's handler and its cold handlers.
    pub fn op(mut self, body: &Tree) -> R<T> {
        let hot = self.handler(&handler_name(self.name), body, false)?;
        Ok(self.colds.into_iter().fold(hot, T::add))
    }

    fn handler(&mut self, name: &str, body: &Tree, cold: bool) -> R<T> {
        let mut ts = std::collections::BTreeSet::new();
        temps(body, &mut ts);
        let decls = ts.into_iter().fold(t(), |acc, n| acc.id("let").id(&temp(n)).p(";"));
        let (code, flow) = self.block(body, false)?;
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

    fn block(&mut self, b: &Tree, saved: bool) -> R<(T, Flow)> {
        let items = list(b)?;
        match sym(&items[0])? {
            "seq" => self.seq(&items[1..], saved),
            "if" => self.guarded(&items[1], items.get(2), items.get(3), saved),
            "or" => self.guarded(&items[1], None, items.get(2), saved),
            "rt" => self.cold(&items[1..], saved),
            "prim" => self.prim(&items[1..], saved),
            other => Err(format!("qc_ops!: {}: unknown Block form {other}", self.op)),
        }
    }

    fn seq(&mut self, bs: &[Tree], mut saved: bool) -> R<(T, Flow)> {
        let mut code = t();
        for (n, b) in bs.iter().enumerate() {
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
    fn arm(&mut self, b: Option<&Tree>, saved: bool) -> R<(T, Flow)> {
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
    fn guarded(&mut self, guard: &Tree, then: Option<&Tree>, other: Option<&Tree>, saved: bool) -> R<(T, Flow)> {
        if self.proved.contains(guard) {
            return Err(format!("qc_ops!: {}: guard {guard:?} checked twice on one path", self.op));
        }
        let g = list(guard)?;
        if sym(&g[0])? != "prim" {
            return Err(format!("qc_ops!: {}: a guard is a prim, got {guard:?}", self.op));
        }
        let (kind, f) = self.callee(&g[1])?;
        let (dst, ins) = if kind == Kind::Opt { (Some(&g[2]), &g[3..]) } else { (None, &g[2..]) };
        let (pre, call) = self.call(&f, ins)?;
        self.proved.push(guard.clone());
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
            _ => return Err(format!("qc_ops!: {}: {guard:?} is not a guard", self.op)),
        };
        let saved = match (tf.ends, ef.ends) {
            (true, _) => ef.saved,
            (_, true) => tf.saved,
            _ => tf.saved && ef.saved,
        };
        Ok((pre.add(code), Flow { ends: tf.ends && ef.ends, saved }))
    }

    /// `(rt B...)`: a cold handler of its own, tail-called.
    fn cold(&mut self, bs: &[Tree], _saved: bool) -> R<(T, Flow)> {
        let name = format!("{}_slow{}", handler_name(self.name), self.colds.len());
        let body = Tree::List(std::iter::once(Tree::Sym("seq".into())).chain(bs.iter().cloned()).collect());
        let proved = std::mem::take(&mut self.proved);
        let cold = self.handler(&name, &body, true)?;
        self.proved = proved;
        self.colds.push(cold);
        let call = t().id(&name).paren(t().id("vm").p(",").id("pc").p(",").id("base"));
        Ok((t().id("become").add(call).p(";"), Flow { ends: true, saved: true }))
    }

    /// A prim's kind and what its use calls: its Rust function, or for an `end` its name.
    fn callee(&self, name: &Tree) -> R<(Kind, String)> {
        let name = sym(name)?;
        let p = self.program.prims.get(name).ok_or(format!("qc_ops!: {}: no prim {name}", self.op))?;
        Ok((p.kind, if p.kind == Kind::End { name } else { &p.path }.to_string()))
    }

    /// `vm.save(next);` unless the path saved it.
    fn save(saved: bool) -> T {
        if saved { t() } else { t().id("vm").p(".").id("save").paren(next_cell()).p(";") }
    }

    fn prim(&mut self, items: &[Tree], saved: bool) -> R<(T, Flow)> {
        let (kind, f) = self.callee(&items[0])?;
        let args = &items[1..];
        let go = |code: T, saved| Ok((code, Flow { ends: false, saved }));
        let fail = t().id("Err").paren(t().paren(t())).p("=>").id("return").add(status("Error"));
        let tried = |call: T| t().id("match").add(call).brace(t().id("Ok").paren(t().id("v")).p("=>").id("v").p(",").add(fail.clone()).p(","));
        match kind {
            Kind::Val => {
                let (pre, call) = self.call(&f, &args[1..])?;
                go(pre.add(self.store(&args[0], call)?), saved)
            }
            Kind::Act | Kind::Sync => {
                let (pre, call) = self.call(&f, args)?;
                let save = if kind == Kind::Sync { Self::save(saved) } else { t() };
                go(save.add(pre).add(call).p(";"), saved || kind == Kind::Sync)
            }
            Kind::Try | Kind::Frame => {
                let (pre, call) = self.call(&f, &args[1..])?;
                let save = if kind == Kind::Try { Self::save(saved) } else { t() };
                go(save.add(pre).add(self.store(&args[0], tried(call))?), true)
            }
            Kind::TryAct => {
                let (pre, call) = self.call(&f, args)?;
                go(Self::save(saved).add(pre).add(tried(call)).p(";"), true)
            }
            Kind::End => self.end(&f, args).map(|code| (code, Flow { ends: true, saved })),
            Kind::Opt | Kind::Test => Err(format!("qc_ops!: {}: guard {} outside if", self.op, sym(&items[0])?)),
        }
    }

    /// `goto PC`, `enter NEXT` (a (pc, base) pair) and `done`.
    fn end(&mut self, name: &str, args: &[Tree]) -> R<T> {
        match name {
            "goto" => {
                let (pre, pc) = self.operand(&args[0])?;
                Ok(pre.add(dispatch(pc, t().id("base"))))
            }
            "enter" => {
                let (pre, to) = self.operand(&args[0])?;
                let part = |n: usize| to.clone().p(".").lit(Literal::usize_unsuffixed(n));
                Ok(pre.add(dispatch(part(0), part(1))))
            }
            "done" => Ok(t().id("return").add(status("Done")).p(";")),
            other => Err(format!("qc_ops!: {}: unknown end {other}", self.op)),
        }
    }

    /// The store of `v` to a destination leaf: a temporary or a register.
    fn store(&self, dst: &Tree, v: T) -> R<T> {
        let items = list(dst)?;
        match sym(&items[0])? {
            "t" => Ok(t().id(&temp(int(&items[1])?)).p("=").add(v).p(";")),
            "r" => Ok(t().id("set").paren(t().id("base").p(",").add(field(items, false)?).p(",").add(v)).p(";")),
            other => Err(format!("qc_ops!: {}: {other} is not a destination", self.op)),
        }
    }

    /// `f(args...)` after the statements that bind its hoisted operands.
    fn call(&mut self, f: &str, args: &[Tree]) -> R<(T, T)> {
        let (mut pre, mut exprs) = (t(), Vec::new());
        for a in args {
            let (p, e) = self.operand(a)?;
            pre = pre.add(p);
            exprs.push(e);
        }
        Ok((pre, path(f).paren(t().commas(exprs))))
    }

    /// An operand: a leaf, or a nested value prim bound to a fresh local first.
    fn operand(&mut self, a: &Tree) -> R<(T, T)> {
        let Tree::List(items) = a else { return Ok((t(), atom(a)?)) };
        if sym(&items[0])? != "prim" {
            return Ok((t(), leaf(items)?));
        }
        let (kind, f) = self.callee(&items[1])?;
        if !matches!(kind, Kind::Val | Kind::Test) {
            return Err(format!("qc_ops!: {}: a nested prim is a value or a test, got {a:?}", self.op));
        }
        let (pre, call) = self.call(&f, &items[2..])?;
        let name = format!("e_{}", self.fresh);
        self.fresh += 1;
        Ok((pre.id("let").id(&name).p("=").add(call).p(";"), t().id(&name)))
    }
}

fn int(t: &Tree) -> R<i64> {
    match t {
        Tree::Int(n) => Ok(*n),
        other => Err(format!("qc_ops!: expected an integer, got {other:?}")),
    }
}

fn atom(a: &Tree) -> R<T> {
    match a {
        Tree::Sym(s) if s == "next" => Ok(next_cell()),
        Tree::Sym(s) if s == "cell" => Ok(t().id("pc").p(".").id("cast_mut").paren(t())),
        Tree::Sym(s) => Ok(path(s)),
        Tree::Int(n) => Ok(t().lit(Literal::i64_unsuffixed(*n))),
        other => Err(format!("qc_ops!: unknown operand {other:?}")),
    }
}

fn leaf(items: &[Tree]) -> R<T> {
    let base = || t().id("base").p(",");
    Ok(match sym(&items[0])? {
        "r" => t().id("reg").paren(base().add(field(items, false)?)),
        "p" => t().id("at").paren(base().add(field(items, false)?)),
        "k" => t().id("i").p(".").id("konst").paren(t().id("OP")),
        "i" => t().path(&["Value", "int"]).paren(field(items, true)?),
        "n" => field(items, false)?,
        "s" => t().id("i").p(".").id("site").paren(t()),
        "j" => t().id("i").p(".").id("target").paren(t()),
        "t" => t().id(&temp(int(&items[1])?)),
        other => return Err(format!("qc_ops!: unknown leaf {other}")),
    })
}
