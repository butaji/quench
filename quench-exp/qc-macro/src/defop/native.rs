//! An op's Block printed inline in natively compiled QuenchCode: the same Blocks the handlers are
//! printed from (`block.rs`), staged for a Rust function instead of a cell. Operand leaves are the
//! form's Rust locals (`(r X)`, `(k X)` bound by the caller, `(s d)` its inline-cache site), the
//! destination `(r a)` is the expression's value, a jump's end (`goto (pick COND (j d) next)`) is
//! its condition as a Rust `bool`, and the runtime fallback (`rt`) runs in place, an error
//! returning the function's `Err`. No resume point exists to save: native code has no cell.

use std::collections::HashMap;

use super::{Kind, Program, list, sym};
use crate::emit::R;
use crate::tokens::{T, t};
use crate::tree::Tree;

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
    proved: Vec<Tree>,
    out: Out,
}

const OUT: &str = "out";

impl<'p> Inline<'p> {
    pub fn new(program: &'p Program, op: &'p str, env: &'p HashMap<&'p str, T>) -> Inline<'p> {
        Inline { program, op, env, fresh: 0, proved: Vec::new(), out: Out::Unit }
    }

    /// The op's Block as one Rust block expression, and what it yields.
    pub fn print(mut self) -> R<(T, Out)> {
        let body = self.program.op(self.op).ok_or(format!("qc native: no op {}", self.op))?;
        let mut temps = std::collections::BTreeSet::new();
        super::block::temps(body, &mut temps);
        let decls = temps.into_iter().fold(t(), |acc, n| acc.id("let").id(&super::block::temp(n)).p(";"));
        let code = self.block(body)?;
        let (head, tail) = match self.out {
            Out::Unit => (t(), t()),
            _ => (t().id("let").id(OUT).p(";"), t().id(OUT)),
        };
        Ok((t().brace(head.add(decls).add(code).add(tail)), self.out))
    }

    fn block(&mut self, b: &Tree) -> R<T> {
        let items = list(b)?;
        match sym(&items[0])? {
            "seq" | "rt" => items[1..].iter().try_fold(t(), |acc, b| Ok(acc.add(self.block(b)?))),
            "if" => self.guarded(&items[1], items.get(2), items.get(3)),
            "or" => self.guarded(&items[1], None, items.get(2)),
            "prim" => self.prim(&items[1..]),
            other => Err(format!("qc native: {}: unknown Block form {other}", self.op)),
        }
    }

    fn arm(&mut self, b: Option<&Tree>) -> R<T> {
        let depth = self.proved.len();
        let r = b.map_or(Ok(t()), |b| self.block(b));
        self.proved.truncate(depth);
        r
    }

    fn guarded(&mut self, guard: &Tree, then: Option<&Tree>, other: Option<&Tree>) -> R<T> {
        if self.proved.contains(guard) {
            return Err(format!("qc native: {}: guard {guard:?} checked twice on one path", self.op));
        }
        let g = list(guard)?;
        let (kind, f) = self.callee(&g[1])?;
        let (dst, ins) = if kind == Kind::Opt { (Some(&g[2]), &g[3..]) } else { (None, &g[2..]) };
        let (pre, call) = self.call(&f, ins)?;
        self.proved.push(guard.clone());
        let then_code = self.arm(then)?;
        self.proved.pop();
        let else_code = self.arm(other)?;
        Ok(pre.add(match (kind, dst) {
            (Kind::Opt, Some(dst)) => {
                let some = t().id("Some").paren(t().id("v")).p("=>").brace(self.store(dst, t().id("v"))?.add(then_code));
                t().id("match").add(call).brace(some.id("None").p("=>").brace(else_code))
            }
            (Kind::Test, _) => t().id("if").add(call).brace(then_code).id("else").brace(else_code),
            _ => return Err(format!("qc native: {}: {guard:?} is not a guard", self.op)),
        }))
    }

    fn callee(&self, name: &Tree) -> R<(Kind, String)> {
        let name = sym(name)?;
        let p = self.program.prims.get(name).ok_or(format!("qc native: {}: no prim {name}", self.op))?;
        Ok((p.kind, p.path.clone()))
    }

    fn prim(&mut self, items: &[Tree]) -> R<T> {
        let name = sym(&items[0])?;
        let (kind, f) = self.callee(&items[0])?;
        let args = &items[1..];
        match kind {
            Kind::Val | Kind::Try => {
                let (pre, call) = self.call(&f, &args[1..])?;
                let v = if kind == Kind::Try { tried(call) } else { call };
                Ok(pre.add(self.store(&args[0], v)?))
            }
            Kind::Act | Kind::Sync => self.call(&f, args).map(|(pre, call)| pre.add(call).p(";")),
            Kind::TryAct => self.call(&f, args).map(|(pre, call)| pre.add(tried(call)).p(";")),
            Kind::End if name == "goto" => self.jump(&args[0]),
            _ => Err(format!("qc native: {}: prim {name} has no native reading", self.op)),
        }
    }

    /// A jump's end `goto (pick COND (j d) next)`: the condition is the expression's value.
    fn jump(&mut self, to: &Tree) -> R<T> {
        match list(to)? {
            [Tree::Sym(p), Tree::Sym(pick), cond, _, Tree::Sym(next)] if p == "prim" && pick == "pick" && next == "next" => {
                let (pre, c) = self.operand(cond)?;
                self.out = Out::Bool;
                Ok(pre.id(OUT).p("=").add(c).p(";"))
            }
            _ => Err(format!("qc native: {}: a jump other than to its target or the next cell", self.op)),
        }
    }

    fn store(&mut self, dst: &Tree, v: T) -> R<T> {
        let items = list(dst)?;
        match (sym(&items[0])?, items.get(1)) {
            ("t", Some(Tree::Int(n))) => Ok(t().id(&super::block::temp(*n)).p("=").add(v).p(";")),
            ("r", Some(Tree::Sym(a))) if a == "a" && items.len() == 2 => {
                self.out = Out::Value;
                Ok(t().id(OUT).p("=").add(v).p(";"))
            }
            _ => Err(format!("qc native: {}: {dst:?} is not a native destination", self.op)),
        }
    }

    fn call(&mut self, f: &str, args: &[Tree]) -> R<(T, T)> {
        let (mut pre, mut exprs) = (t(), Vec::new());
        for a in args {
            let (p, e) = self.operand(a)?;
            pre = pre.add(p);
            exprs.push(e);
        }
        Ok((pre, super::block::path(f).paren(t().commas(exprs))))
    }

    fn operand(&mut self, a: &Tree) -> R<(T, T)> {
        let items = match a {
            Tree::Sym(s) if s == "vm" => return Ok((t(), t().id("vm"))),
            // Native code has no cell for a fill to specialize.
            Tree::Sym(s) if s == "cell" => return Ok((t(), super::block::path("std::ptr::null_mut").paren(t()))),
            Tree::Sym(s) => return Ok((t(), super::block::path(s))),
            Tree::Int(n) => return Ok((t(), t().lit(proc_macro::Literal::i64_unsuffixed(*n)))),
            Tree::List(items) => items,
            other => return Err(format!("qc native: {}: unknown operand {other:?}", self.op)),
        };
        match (sym(&items[0])?, items.get(1)) {
            ("prim", _) => self.nested(items),
            ("t", Some(Tree::Int(n))) => Ok((t(), t().id(&super::block::temp(*n)))),
            // A jump's flag: a native jump is taken when its condition holds.
            ("n", _) => Ok((t(), t().lit(proc_macro::Literal::usize_unsuffixed(0)))),
            ("r" | "k" | "s", Some(Tree::Sym(f))) if items.len() == 2 => {
                let e = self.env.get(f.as_str()).ok_or(format!("qc native: {}: field {f} is not bound", self.op))?;
                Ok((t(), e.clone()))
            }
            _ => Err(format!("qc native: {}: leaf {a:?} has no native reading", self.op)),
        }
    }

    /// A nested value prim, bound to a fresh local first.
    fn nested(&mut self, items: &[Tree]) -> R<(T, T)> {
        let (kind, f) = self.callee(&items[1])?;
        if !matches!(kind, Kind::Val | Kind::Test) {
            return Err(format!("qc native: {}: a nested prim is a value or a test", self.op));
        }
        let (pre, call) = self.call(&f, &items[2..])?;
        let name = format!("e_{}", self.fresh);
        self.fresh += 1;
        Ok((pre.id("let").id(&name).p("=").add(call).p(";"), t().id(&name)))
    }
}

/// `match call { Ok(v) => v, Err(()) => return Err(vm.err) }`: an error leaves its value in `vm.err`.
fn tried(call: T) -> T {
    let ok = t().id("Ok").paren(t().id("v")).p("=>").id("v").p(",");
    let err = t().id("Err").paren(t().paren(t())).p("=>").id("return").id("Err").paren(t().id("vm").p(".").id("err")).p(",");
    t().id("match").add(call).brace(ok.add(err))
}
