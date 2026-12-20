//! An op's Block printed inline in natively compiled QuenchCode: the same Blocks the handlers are
//! printed from (`block.rs`), staged for a Rust function instead of a cell. Operand leaves are the
//! form's Rust locals (`(r X)`, `(k X)` bound by the caller, `(s d)` its inline-cache site), the
//! destination `(r a)` is the expression's value, a jump's end (`goto (pick COND (j d) next)`) is
//! its condition as a Rust `bool`, and the runtime fallback (`rt`) runs in place, an error
//! returning the function's `Err`. No resume point exists to save: native code has no cell.

use std::collections::HashMap;

use super::{Kind, Program, decode};

/// The payload type of the prim `name` at a use of `kind`: its row's result, the payload of an `opt`.
fn payload_of(program: &Program, op: &str, name: ql::block::Ref, kind: Kind) -> crate::dev::codegen::emit::R<crate::dev::codegen::tokens::T> {
    let name = program.sym(name)?;
    let sig = program.prims.get(name).and_then(|p| p.sig.as_ref()).ok_or_else(|| format!("qc native: {op}: {name} has no result type"))?;
    slot_payload(kind, &sig.ret)
}

/// The Rust type of a coded result's payload, as its signature names it (`vm/wire.rs`).
fn payload_ty(sym: &str) -> crate::dev::codegen::emit::R<crate::dev::codegen::tokens::T> {
    Ok(match sym {
        "value" => t().path(&["crate", "value", "Value"]),
        "bool" => t().id("bool"),
        "unit" => t().paren(t()),
        "next" => t().path(&["crate", "vm", "frame", "Next"]),
        opt if opt.starts_with("opt-") => t().id("Option").p("<").add(payload_ty(&opt[4..])?).p(">"),
        other => return Err(format!("qc native: no payload type for {other}")),
    })
}

/// The payload type of a coded prim's slot at a use of `kind`: an `opt` row's `opt-` is not part of it.
fn slot_payload(kind: Kind, ret: &str) -> crate::dev::codegen::emit::R<crate::dev::codegen::tokens::T> {
    payload_ty(if kind == Kind::Opt { ret.strip_prefix("opt-").unwrap_or(ret) } else { ret })
}
use ql::block::{Atom, Ref};
use crate::dev::codegen::emit::R;
use crate::dev::codegen::tokens::{T, t};

/// The op Block's value: a Rust `Value`, a `bool` (a jump), or nothing (a store).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Out {
    Value,
    Bool,
    Unit,
}

pub struct Inline<'p> {
    program: &'p Program,
    op: &'p str,
    /// The operand fields' Rust expressions: `a`, `b`, `c` (registers or constants) and `d` (site).
    env: &'p HashMap<&'p str, T>,
    fresh: usize,
    proved: Vec<Ref>,
    out: Out,
}

const OUT: &str = "out";

impl<'p> Inline<'p> {
    pub fn new(program: &'p Program, op: &'p str, env: &'p HashMap<&'p str, T>) -> Inline<'p> {
        Inline { program, op, env, fresh: 0, proved: Vec::new(), out: Out::Unit }
    }

    /// The op's Block as one Rust block expression, and what it yields.
    pub fn print(mut self) -> R<(T, Out)> {
        let body = self.program.op(self.op).ok_or_else(|| format!("qc native: no op {}", self.op))?;
        let mut temps = std::collections::BTreeSet::new();
        super::leaf::temps(self.program, body, &mut temps);
        let decls = temps.into_iter().fold(t(), |acc, n| acc.id("let").id(&super::leaf::temp(n)).p(";"));
        let code = self.block(body)?;
        let (head, tail) = match self.out {
            Out::Unit => (t(), t()),
            _ => (t().id("let").id(OUT).p(";"), t().id(OUT)),
        };
        Ok((t().brace(head.add(decls).add(code).add(tail)), self.out))
    }

    fn block(&mut self, b: Ref) -> R<T> {
        let p = self.program;
        let items = p.list(b)?;
        match p.sym(items[0])? {
            "seq" | "rt" => items[1..].iter().try_fold(t(), |acc, &b| Ok(acc.add(self.block(b)?))),
            "if" => self.guarded(items[1], items.get(2).copied(), items.get(3).copied()),
            "or" => self.guarded(items[1], None, items.get(2).copied()),
            "prim" => self.prim(&items[1..]),
            other => Err(format!("qc native: {}: unknown Block form {other}", self.op)),
        }
    }

    fn arm(&mut self, b: Option<Ref>) -> R<T> {
        let depth = self.proved.len();
        let r = b.map_or(Ok(t()), |b| self.block(b));
        self.proved.truncate(depth);
        r
    }

    fn guarded(&mut self, guard: Ref, then: Option<Ref>, other: Option<Ref>) -> R<T> {
        let p = self.program;
        if self.proved.iter().any(|&g| p.b.same(g, guard)) {
            return Err(format!("qc native: {}: guard {} checked twice on one path", self.op, p.text(guard)));
        }
        let g = p.list(guard)?;
        let (kind, f) = self.callee(g[1])?;
        let (dst, ins) = if matches!(kind, Kind::Opt | Kind::Refine) { (Some(g[2]), &g[3..]) } else { (None, &g[2..]) };
        let (pre, call, o) = if kind == Kind::Opt {
            self.coded(&f, ins)?
        } else {
            let (pre, call) = self.call(&f, ins)?;
            (pre, call, t())
        };
        self.proved.push(guard);
        let then_code = self.arm(then)?;
        self.proved.pop();
        let else_code = self.arm(other)?;
        Ok(pre.add(match (kind, dst) {
            (Kind::Opt, Some(dst)) => {
                let ty = payload_of(self.program, self.op, g[1], Kind::Opt)?;
                self.unwrapped(call, &o, ty, dst, then_code, else_code)?
            }
            (Kind::Refine, Some(dst)) => {
                let some = t().id("Some").paren(t().id("v")).p("=>").brace(self.store(dst, t().id("v"))?.add(then_code));
                t().id("match").add(call).brace(some.id("None").p("=>").brace(else_code))
            }
            (Kind::Test, _) => t().id("if").add(call).brace(then_code).id("else").brace(else_code),
            _ => return Err(format!("qc native: {}: {} is not a guard", self.op, p.text(guard))),
        }))
    }

    /// `match CALL { NONE => other, c => { dst = payload; then } }`: an `opt` guard.
    fn unwrapped(&mut self, call: T, o: &T, ty: T, dst: Ref, then_code: T, else_code: T) -> R<T> {
        let some = t().id("c").p("=>").brace(self.store(dst, decode(o, ty))?.add(then_code));
        Ok(t().id("match").add(call).brace(t().path(&["crate", "vm", "wire", "NONE"]).p("=>").brace(else_code).add(some)))
    }

    fn callee(&self, name: Ref) -> R<(Kind, String)> {
        let name = self.program.sym(name)?;
        let p = self.program.prims.get(name).ok_or_else(|| format!("qc native: {}: no prim {name}", self.op))?;
        Ok((p.kind, p.path.clone()))
    }

    fn prim(&mut self, items: &[Ref]) -> R<T> {
        let name = self.program.sym(items[0])?;
        let (kind, f) = self.callee(items[0])?;
        let args = &items[1..];
        match kind {
            Kind::Val => {
                let (pre, call) = self.call(&f, &args[1..])?;
                Ok(pre.add(self.store(args[0], call)?))
            }
            Kind::Try => {
                let (pre, call, o) = self.coded(&f, &args[1..])?;
                let ty = payload_of(self.program, self.op, items[0], kind)?;
                Ok(pre.add(self.store(args[0], tried(call, &o, ty))?))
            }
            Kind::Act | Kind::Sync => self.call(&f, args).map(|(pre, call)| pre.add(call).p(";")),
            Kind::TryAct => {
                let (pre, call, _) = self.coded(&f, args)?;
                Ok(pre.add(failed(call)).p(";"))
            }
            Kind::End if name == "goto" => self.jump(args[0]),
            _ => Err(format!("qc native: {}: prim {name} has no native reading", self.op)),
        }
    }

    /// A jump's end `goto (pick COND (j d) next)`: the condition is the expression's value.
    fn jump(&mut self, to: Ref) -> R<T> {
        let p = self.program;
        match *p.list(to)? {
            [h, pick, cond, _, next] if p.b.sym(h) == Some("prim") && p.b.sym(pick) == Some("pick") && p.b.sym(next) == Some("next") => {
                let (pre, c) = self.operand(cond)?;
                self.out = Out::Bool;
                Ok(pre.id(OUT).p("=").add(c).p(";"))
            }
            _ => Err(format!("qc native: {}: a jump other than to its target or the next cell", self.op)),
        }
    }

    fn store(&mut self, dst: Ref, v: T) -> R<T> {
        let p = self.program;
        match p.b.form(dst) {
            Some(("t", &[n])) => Ok(t().id(&super::leaf::temp(p.int(n)?)).p("=").add(v).p(";")),
            Some(("r", &[a])) if p.b.sym(a) == Some("a") => {
                self.out = Out::Value;
                Ok(t().id(OUT).p("=").add(v).p(";"))
            }
            _ => Err(format!("qc native: {}: {} is not a native destination", self.op, p.text(dst))),
        }
    }

    fn call(&mut self, f: &str, args: &[Ref]) -> R<(T, T)> {
        let (pre, exprs) = super::leaf::operands(args, |a| self.operand(a))?;
        Ok((pre, super::leaf::path(f).paren(t().commas(exprs))))
    }

    /// A call of a prim that returns a code (`vm/wire.rs`): the code, and the slot `o` its payload
    /// is read from, declared with the operands' statements.
    fn coded(&mut self, f: &str, args: &[Ref]) -> R<(T, T, T)> {
        let (pre, mut exprs) = super::leaf::operands(args, |a| self.operand(a))?;
        let o = format!("o_{}", self.fresh);
        self.fresh += 1;
        let slot = t().id("let").id("mut").id(&o).p("=").path(&["crate", "vm", "wire", "Out", "default"]).paren(t()).p(";");
        exprs.push(t().p("&").id("mut").id(&o));
        Ok((pre.add(slot), super::leaf::path(f).paren(t().commas(exprs)), t().id(&o)))
    }

    fn operand(&mut self, a: Ref) -> R<(T, T)> {
        let p = self.program;
        match p.b.atom(a) {
            Atom::Sym(b"vm") => return Ok((t(), t().id("vm"))),
            // Native code has no cell for a fill to specialize.
            Atom::Sym(b"cell") => return Ok((t(), super::leaf::path("std::ptr::null_mut").paren(t()))),
            Atom::Sym(_) => return Ok((t(), super::leaf::path(p.sym(a)?))),
            Atom::Int(n) => return Ok((t(), t().lit(proc_macro2::Literal::i64_unsuffixed(n)))),
            Atom::Node(_) => {}
            _ => return Err(format!("qc native: {}: unknown operand {}", self.op, p.text(a))),
        }
        match p.b.form(a) {
            Some(("prim", items)) => self.nested(items),
            Some(("t", &[n])) => Ok((t(), t().id(&super::leaf::temp(p.int(n)?)))),
            // A native jump is taken when its condition holds.
            Some(("n", &[f])) if p.sym(f)? == "c" => Ok((t(), t().lit(proc_macro2::Literal::usize_unsuffixed(0)))),
            Some(("r" | "i" | "n" | "k" | "s", &[f])) => {
                let f = p.sym(f)?;
                let e = self.env.get(f).ok_or_else(|| format!("qc native: {}: field {f} is not bound", self.op))?;
                Ok((t(), e.clone()))
            }
            _ => Err(format!("qc native: {}: leaf {} has no native reading", self.op, p.text(a))),
        }
    }

    /// A nested value prim (its name and arguments), bound to a fresh local first.
    fn nested(&mut self, items: &[Ref]) -> R<(T, T)> {
        let (kind, f) = self.callee(items[0])?;
        if !matches!(kind, Kind::Val | Kind::Test) {
            return Err(format!("qc native: {}: a nested prim is a value or a test", self.op));
        }
        let (pre, call) = self.call(&f, &items[1..])?;
        let name = format!("e_{}", self.fresh);
        self.fresh += 1;
        Ok((pre.id("let").id(&name).p("=").add(call).p(";"), t().id(&name)))
    }
}

/// `match CALL { ERR => return Err(vm.err), _ => {} }`: a coded `Result` with no payload.
fn failed(call: T) -> T {
    let err = t().path(&["crate", "vm", "wire", "ERR"]).p("=>").id("return").id("Err").paren(t().id("vm").p(".").id("err")).p(",");
    t().id("match").add(call).brace(err.id("_").p("=>").brace(t()))
}

/// `match CALL { ERR => return Err(vm.err), c => payload }`: an error leaves its value in `vm.err`.
fn tried(call: T, o: &T, ty: T) -> T {
    let err = t().path(&["crate", "vm", "wire", "ERR"]).p("=>").id("return").id("Err").paren(t().id("vm").p(".").id("err")).p(",");
    t().id("match").add(call).brace(err.id("c").p("=>").add(decode(o, ty)))
}
