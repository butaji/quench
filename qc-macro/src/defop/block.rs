//! One op's Block printed as its handler: `extern "rust-preserve-none" fn h_<Op>(vm, pc, base) ->
//! Status`, the fast path in registers, ending in a tail call (`dispatch!`, `become`). Each `(rt
//! B...)` becomes a `#[cold]` handler the fast path tail-calls, so the fast path makes no call.
//!
//! Forms: `(seq B...)`, `(if GUARD THEN [ELSE])`, `(or GUARD ELSE)` (= `(if GUARD (seq) ELSE)`),
//! `(rt B...)` and `(prim NAME ARG...)`; a Block that falls through continues at the next cell.
//! A nested prim (`val` or `test`) is an operand; the leaves are `leaf.rs`'s.
//!
//! The resume point is derived, not written: it is saved on a path just before the first prim
//! whose kind needs it (`try`, `try-act`, `sync`), and a `frame` prim records it itself. A guard
//! repeated on one path is an error: a fact is checked once.

use proc_macro::Literal;

use super::leaf::{atom, field, handler_name, leaf, next_cell, path, temp, temps};
use super::{Kind, Program};
use crate::block::Ref;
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


fn status(s: &str) -> T {
    t().path(&["Status", s])
}

/// The payload of a coded call's code `c` and slot `o`, decoded as `ty`.
fn decode(o: &T, ty: T) -> T {
    t().p("<").add(ty).id("as").path(&["crate", "vm", "wire", "Decode"]).p(">").p("::").id("decode").paren(t().id("c").p(",").p("&").add(o.clone()))
}

/// The payload type of the prim `name` at a use of `kind`: its row's result, the payload of an `opt`.
pub fn payload_of(program: &Program, op: &str, name: Ref, kind: Kind) -> R<T> {
    let name = program.sym(name)?;
    let sig = program.prims.get(name).and_then(|p| p.sig.as_ref()).ok_or_else(|| format!("qc_ops!: {op}: {name} has no result type"))?;
    let ret = if kind == Kind::Opt { sig.ret.strip_prefix("opt-").unwrap_or(&sig.ret) } else { &sig.ret };
    super::prim::payload_ty(ret)
}

/// The value of a coded `Result` call: its payload, or the handler's error on `ERR`.
fn tried(call: T, o: &T, ty: T) -> T {
    let fail = t().path(&["crate", "vm", "wire", "ERR"]).p("=>").id("return").add(status("Error")).p(",");
    t().id("match").add(call).brace(fail.id("c").p("=>").add(decode(o, ty)))
}

/// The statement of a coded `Result` call with no payload: the handler's error on `ERR`.
fn failed(call: T) -> T {
    t().id("match").add(call).brace(t().path(&["crate", "vm", "wire", "ERR"]).p("=>").id("return").add(status("Error")).p(",").id("_").p("=>").brace(t()))
}

/// `dispatch!(vm, PC, BASE);`
fn dispatch(pc: T, base: T) -> T {
    t().id("dispatch").p("!").paren(t().id("vm").p(",").add(pc).p(",").add(base)).p(";")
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
        let head = t().id("const").id("OP").p(":").id("Op").p("=").path(&["Op", super::variant(self.op)]).p(";");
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
        let (dst, ins) = if matches!(kind, Kind::Opt | Kind::Refine) { (Some(g[2]), &g[3..]) } else { (None, &g[2..]) };
        let (pre, call, o) = if kind == Kind::Opt {
            self.coded(&f, ins)?
        } else {
            let (pre, call) = self.call(&f, ins)?;
            (pre, call, t())
        };
        self.proved.push(guard);
        let (then_code, tf) = self.arm(then, saved)?;
        self.proved.pop();
        let (else_code, ef) = self.arm(other, saved)?;
        let code = match (kind, dst) {
            (Kind::Opt, Some(dst)) => {
                let none = t().path(&["crate", "vm", "wire", "NONE"]).p("=>").brace(else_code);
                let ty = payload_of(p, self.op, g[1], Kind::Opt)?;
                let some = t().id("c").p("=>").brace(self.store(dst, decode(&o, ty))?.add(then_code));
                t().id("match").add(call).brace(none.add(some))
            }
            (Kind::Refine, Some(dst)) => {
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
        let p = self.program.prims.get(name).ok_or_else(|| format!("qc_ops!: {}: no prim {name}", self.op))?;
        Ok((p.kind, if p.kind == Kind::End { name } else { &p.path }.to_string()))
    }

    /// `vm.save(next);` unless the path saved it.
    fn save(saved: bool) -> T {
        if saved { t() } else { t().id("vm").p(".").id("save").paren(next_cell()).p(";") }
    }

    /// The type a coded call's payload is decoded to: its row's result (an `opt` guard's is the
    /// payload of its option).
    fn payload(&self, name: Ref, kind: Kind) -> R<T> {
        payload_of(self.program, self.op, name, kind)
    }

    fn prim(&mut self, items: &[Ref], saved: bool) -> R<(T, Flow)> {
        let (kind, f) = self.callee(items[0])?;
        let args = &items[1..];
        let go = |code: T, saved| Ok((code, Flow { ends: false, saved }));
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
                let (pre, call, o) = self.coded(&f, &args[1..])?;
                let save = if kind == Kind::Try { Self::save(saved) } else { t() };
                let ty = self.payload(items[0], kind)?;
                go(save.add(pre).add(self.store(args[0], tried(call, &o, ty))?), true)
            }
            Kind::TryAct => {
                let (pre, call, _) = self.coded(&f, args)?;
                go(Self::save(saved).add(pre).add(failed(call)).p(";"), true)
            }
            Kind::End => self.end(&f, args).map(|code| (code, Flow { ends: true, saved })),
            Kind::Opt | Kind::Refine | Kind::Test => Err(format!("qc_ops!: {}: guard {} outside if", self.op, self.program.sym(items[0])?)),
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
        let (pre, exprs) = self.operands(args)?;
        Ok((pre, path(f).paren(t().commas(exprs))))
    }

    /// A call of a prim that returns a code and a payload (`vm/wire.rs`): the code, and the slot
    /// `o` its payload is read from, declared with the operands' statements.
    fn coded(&mut self, f: &str, args: &[Ref]) -> R<(T, T, T)> {
        let (pre, mut exprs) = self.operands(args)?;
        let o = format!("o_{}", self.fresh);
        self.fresh += 1;
        let zero = || t().lit(Literal::usize_unsuffixed(0));
        let slot = t().id("let").id("mut").id(&o).p("=").path(&["crate", "vm", "wire", "Out"]).brace(t().id("w0").p(":").add(zero()).p(",").id("w1").p(":").add(zero())).p(";");
        exprs.push(t().p("&").id("mut").id(&o));
        Ok((pre.add(slot), path(f).paren(t().commas(exprs)), t().id(&o)))
    }

    /// The hoisted operands' statements and their expressions.
    fn operands(&mut self, args: &[Ref]) -> R<(T, Vec<T>)> {
        let (mut pre, mut exprs) = (t(), Vec::new());
        for &a in args {
            let (p, e) = self.operand(a)?;
            pre = pre.add(p);
            exprs.push(e);
        }
        Ok((pre, exprs))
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
