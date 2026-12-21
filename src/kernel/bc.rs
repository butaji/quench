//! The bytecode printer: a KQ term to register code, one `Code` per `fn`. Closure conversion: a
//! closure's free variables are captured by index into its environment vector; `let` variables and
//! parameters are registers. `letrec` allocates its closures first, then patches their captured
//! registers after each stage. An op is a `Prim` (or `Int2`) whose opcode is its index in `ops::OPS`.
//! `reset` and `shift` take their bodies as closures, so the VM runs them as frames.

use std::rc::Rc;

use super::ops;
use super::{Name, Term, Value};

/// Where an operand is read from: a register of the frame, a captured variable, or a constant.
#[derive(Clone)]
pub enum Arg {
    Reg(u16),
    Env(u16),
    Const(u16),
}

pub enum Insn {
    Load { dst: u16, src: Arg },
    Prim { op: u16, dst: u16, args: Box<[Arg]> },
    /// A two-operand int row (`ops::int_fast`), with its inlined function `f`.
    Int2 { op: u16, f: fn(i64, i64) -> i64, dst: u16, a: Arg, b: Arg },
    /// An int row whose second operand is an int constant `imm`.
    IntImm { op: u16, f: fn(i64, i64) -> i64, dst: u16, a: Arg, imm: i64 },
    /// A two-operand float row (`ops::float_fast`), with its inlined function `f`.
    Flt2 { op: u16, f: fn(f64, f64) -> Value, dst: u16, a: Arg, b: Arg },
    Make { dst: u16, code: Rc<Code>, caps: Box<[Arg]> },
    Patch { clo: u16, slot: u16, src: u16 },
    Fail(Name),
    Jump { to: usize },
    JumpIfFalse { c: Arg, to: usize },
    Call { dst: u16, f: Arg, args: Box<[Arg]> },
    TailCall { f: Arg, args: Box<[Arg]> },
    Ret(Arg),
    Reset { dst: u16, f: Arg },
    Shift { dst: u16, f: Arg },
}

/// A compiled function: its parameter count, register count (parameters first), constants, code.
pub struct Code { pub params: usize, pub nregs: usize, pub consts: Box<[Value]>, pub insns: Box<[Insn]> }

/// The code of a whole program: a function of no parameters and no captures.
pub fn compile(term: &Term) -> Rc<Code> {
    Rc::new(Fun::code(&[], &[], term))
}

/// The state of one function being printed; `scope` holds the names in scope, innermost last.
struct Fun { insns: Vec<Insn>, consts: Vec<Value>, nregs: usize, scope: Vec<(Name, Arg)> }

impl Fun {
    /// The code of a function of `params` that captures `caps`: captured name `i` is `Env(i)`.
    fn code(params: &[Name], caps: &[Name], body: &Term) -> Code {
        let mut f = Fun { insns: Vec::new(), consts: Vec::new(), nregs: params.len(), scope: Vec::new() };
        f.scope.extend(params.iter().enumerate().map(|(i, p)| (p.clone(), Arg::Reg(i as u16))));
        f.scope.extend(caps.iter().enumerate().map(|(i, n)| (n.clone(), Arg::Env(i as u16))));
        f.tail(body);
        Code { params: params.len(), nregs: f.nregs, consts: f.consts.into(), insns: f.insns.into() }
    }

    fn temp(&mut self) -> u16 {
        self.nregs += 1;
        (self.nregs - 1) as u16
    }

    fn konst(&mut self, v: Value) -> Arg {
        self.consts.push(v);
        Arg::Const((self.consts.len() - 1) as u16)
    }

    fn lookup(&self, n: &Name) -> Option<Arg> {
        self.scope.iter().rev().find(|(m, _)| Rc::ptr_eq(m, n)).map(|(_, a)| a.clone())
    }

    /// The location of `t`'s value: a constant, a variable's own location, or else a fresh register.
    fn arg(&mut self, t: &Term) -> Arg {
        let known = match t {
            Term::Lit(v) => return self.konst(v.clone()),
            Term::Var(_, n) => self.lookup(n),
            _ => None,
        };
        known.unwrap_or_else(|| {
            let r = self.temp();
            self.into(t, r);
            Arg::Reg(r)
        })
    }

    fn args(&mut self, xs: &[Rc<Term>]) -> Box<[Arg]> {
        xs.iter().map(|x| self.arg(x)).collect()
    }

    /// Emits the code of `t`, leaving its value in register `dst`.
    fn into(&mut self, t: &Term, dst: u16) {
        let insn = match t {
            Term::Lit(v) => Insn::Load { dst, src: self.konst(v.clone()) },
            Term::Var(_, n) => match self.lookup(n) {
                Some(src) => Insn::Load { dst, src },
                None => Insn::Fail(n.clone()),
            },
            Term::Fn(ps, body) => {
                self.closure_into(ps, body, dst);
                return;
            }
            Term::Let(ns, inits, body) => {
                let mark = self.binds(ns, inits);
                self.into(body, dst);
                self.scope.truncate(mark);
                return;
            }
            Term::If(c, a, b) => {
                let c = self.arg(c);
                let jf = self.jump(Insn::JumpIfFalse { c, to: 0 });
                self.into(a, dst);
                let j = self.jump(Insn::Jump { to: 0 });
                self.patch(jf);
                self.into(b, dst);
                self.patch(j);
                return;
            }
            Term::App(xs) => {
                let f = self.arg(&xs[0]);
                Insn::Call { dst, f, args: self.args(&xs[1..]) }
            }
            Term::Op(i, xs) => {
                let args = self.args(xs);
                let name = ops::OPS[*i].0;
                let imm = match &args[..] {
                    [_, Arg::Const(k)] => match self.consts[*k as usize] { Value::Int(n) => Some(n), _ => None },
                    _ => None,
                };
                match (ops::int_fast(name), ops::float_fast(name), &args[..], imm) {
                    (Some(f), _, [a, _], Some(imm)) => Insn::IntImm { op: *i as u16, f, dst, a: a.clone(), imm },
                    (Some(f), _, [a, b], None) => Insn::Int2 { op: *i as u16, f, dst, a: a.clone(), b: b.clone() },
                    (_, Some(f), [a, b], _) => Insn::Flt2 { op: *i as u16, f, dst, a: a.clone(), b: b.clone() },
                    _ => Insn::Prim { op: *i as u16, dst, args },
                }
            }
            Term::Reset(body) => Insn::Reset { dst, f: self.closure(&[], body) },
            Term::Shift(k, body) => Insn::Shift { dst, f: self.closure(std::slice::from_ref(k), body) },
        };
        self.insns.push(insn);
    }

    /// Emits the code of `t` in tail position: it returns `t`'s value, and a call is a `TailCall`.
    fn tail(&mut self, t: &Term) {
        match t {
            Term::If(c, a, b) => {
                let c = self.arg(c);
                let jf = self.jump(Insn::JumpIfFalse { c, to: 0 });
                self.tail(a);
                self.patch(jf);
                self.tail(b);
            }
            Term::Let(ns, inits, body) => {
                let mark = self.binds(ns, inits);
                self.tail(body);
                self.scope.truncate(mark);
            }
            Term::App(xs) => {
                let f = self.arg(&xs[0]);
                let args = self.args(&xs[1..]);
                self.insns.push(Insn::TailCall { f, args });
            }
            _ => {
                let a = self.arg(t);
                self.insns.push(Insn::Ret(a));
            }
        }
    }

    /// Pushes a jump (its target is set by `patch`); returns its index.
    fn jump(&mut self, insn: Insn) -> usize {
        self.insns.push(insn);
        self.insns.len() - 1
    }

    /// Sets the jump at `at` to the next instruction.
    fn patch(&mut self, at: usize) {
        let here = self.insns.len();
        if let Insn::Jump { to } | Insn::JumpIfFalse { to, .. } = &mut self.insns[at] {
            *to = here
        }
    }

    /// Binds `names` to fresh registers and runs `inits` in letrec order: the closures first, then
    /// the other inits. The closures' captured registers are patched after each stage, so a closure
    /// that runs during an init sees the bindings of the whole group. Returns the scope mark.
    fn binds(&mut self, names: &[Name], inits: &[Rc<Term>]) -> usize {
        let mark = self.scope.len();
        let regs: Vec<u16> = names.iter().map(|_| self.temp()).collect();
        self.scope.extend(names.iter().zip(&regs).map(|(n, &r)| (n.clone(), Arg::Reg(r))));
        let pairs = || inits.iter().zip(&regs).map(|(init, &r)| (&**init, r));
        let mut patches = Vec::new();
        for (init, r) in pairs() {
            if let Term::Fn(ps, body) = init {
                patches.push((r, self.closure_into(ps, body, r)));
            }
        }
        self.patch_all(&patches);
        for (init, r) in pairs() {
            if !matches!(init, Term::Fn(..)) {
                self.into(init, r);
            }
        }
        self.patch_all(&patches);
        mark
    }

    /// Emits the patches of each closure's register captures: (closure register, [(slot, register)]).
    fn patch_all(&mut self, patches: &[(u16, Vec<(u16, u16)>)]) {
        for (clo, slots) in patches {
            self.insns.extend(slots.iter().map(|&(slot, src)| Insn::Patch { clo: *clo, slot, src }));
        }
    }

    /// A closure of `params` and `body` into register `dst`. Returns the captures that come from
    /// registers, as (slot, register), for the letrec patch.
    fn closure_into(&mut self, params: &[Name], body: &Term, dst: u16) -> Vec<(u16, u16)> {
        let mut free = Vec::new();
        free_vars(body, &mut params.to_vec(), &mut free);
        let caps: Vec<(Name, Arg)> = free.into_iter().filter_map(|n| self.lookup(&n).map(|a| (n, a))).collect();
        let from_regs = caps.iter().enumerate().filter_map(|(s, (_, a))| if let Arg::Reg(r) = a { Some((s as u16, *r)) } else { None }).collect();
        let names: Vec<Name> = caps.iter().map(|(n, _)| n.clone()).collect();
        let code = Fun::code(params, &names, body);
        let caps = caps.into_iter().map(|(_, a)| a).collect();
        self.insns.push(Insn::Make { dst, code: Rc::new(code), caps });
        from_regs
    }

    /// A closure of `params` and `body` in a fresh register.
    fn closure(&mut self, params: &[Name], body: &Term) -> Arg {
        let dst = self.temp();
        self.closure_into(params, body, dst);
        Arg::Reg(dst)
    }
}

/// The variables of `t` not bound in `bound` (the enclosing binders, on entry), each once, in `out`.
fn free_vars(t: &Term, bound: &mut Vec<Name>, out: &mut Vec<Name>) {
    match t {
        Term::Lit(_) => {}
        Term::Var(_, n) => {
            if !bound.iter().any(|b| Rc::ptr_eq(b, n)) && !out.iter().any(|o| Rc::ptr_eq(o, n)) {
                out.push(n.clone());
            }
        }
        Term::Fn(ps, body) => under(bound, ps, |bound| free_vars(body, bound, out)),
        Term::Let(ns, inits, body) => under(bound, ns, |bound| {
            inits.iter().for_each(|x| free_vars(x, bound, out));
            free_vars(body, bound, out);
        }),
        Term::If(c, a, b) => [c, a, b].into_iter().for_each(|x| free_vars(x, bound, out)),
        Term::Reset(b) => free_vars(b, bound, out),
        Term::Shift(k, b) => under(bound, std::slice::from_ref(k), |bound| free_vars(b, bound, out)),
        Term::App(xs) | Term::Op(_, xs) => xs.iter().for_each(|x| free_vars(x, bound, out)),
    }
}

/// Runs `f` with `names` added to `bound`.
fn under(bound: &mut Vec<Name>, names: &[Name], f: impl FnOnce(&mut Vec<Name>)) {
    let mark = bound.len();
    bound.extend(names.iter().cloned());
    f(bound);
    bound.truncate(mark);
}
