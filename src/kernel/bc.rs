
use std::rc::Rc;

use super::mem::{Mem, W};
use super::ops;
use super::{Name, Term, Value, lower};

#[derive(Clone)]
pub enum Arg {
    Reg(u16),
    Env(u16),
    Const(u16),
}

pub enum Insn {
    Load { dst: u16, src: Arg },
    Prim { op: u16, dst: u16, args: Box<[Arg]> },
    Get { dst: u16, p: Arg, i: Arg },
    Put { dst: u16, p: Arg, i: Arg, v: Arg },
    IntRR { op: u16, f: fn(i64, i64) -> i64, dst: u16, a: u16, b: u16 },
    IntRI { op: u16, f: fn(i64, i64) -> i64, dst: u16, a: u16, imm: i64 },
    Br { op: u16, f: fn(i64, i64) -> i64, a: Arg, b: Arg, to: usize },
    Flt2 { op: u16, f: fn(f64, f64) -> W, dst: u16, a: Arg, b: Arg },
    Make { dst: u16, code: u32, caps: Box<[Arg]> },
    Patch { clo: u16, slot: u16, src: u16 },
    Fail(Name),
    Jump { to: usize },
    JumpIfFalse { c: Arg, to: usize },
    Call { dst: u16, f: Arg, args: Box<[Arg]>, dead: std::ops::Range<u16> },
    TailCall { f: Arg, args: Box<[Arg]> },
    Ret(Arg),
    Reset { dst: u16, f: Arg },
    Shift { dst: u16, f: Arg },
}

const COMMUTATIVE: &[&str] = &["%add", "%mul", "%and", "%or", "%xor", "%eq"];

pub struct Code { pub name: Name, pub params: usize, pub nregs: usize, pub consts: Box<[W]>, pub insns: Box<[Insn]> }

impl Code {
    pub fn scratch(&self) -> u16 { (self.nregs - 1) as u16 }
}

pub fn compile(term: &Term, mem: &mut Mem) -> (Vec<Code>, u32) {
    let mut codes = Vec::new();
    let top = Fun::code(&mut codes, mem, super::intern("program"), &[], &[], term);
    (codes, top)
}

struct Fun<'a> { name: Name, codes: &'a mut Vec<Code>, mem: &'a mut Mem, insns: Vec<Insn>, consts: Vec<W>, nregs: usize, top: usize, scope: Vec<(Name, Arg)> }

impl Fun<'_> {
    fn code(codes: &mut Vec<Code>, mem: &mut Mem, name: Name, params: &[Name], caps: &[Name], body: &Term) -> u32 {
        let mut f = Fun { name: name.clone(), codes, mem, insns: Vec::new(), consts: Vec::new(), nregs: params.len(), top: params.len(), scope: Vec::new() };
        f.scope.extend(params.iter().enumerate().map(|(i, p)| (p.clone(), Arg::Reg(i as u16))));
        f.scope.extend(caps.iter().enumerate().map(|(i, n)| (n.clone(), Arg::Env(i as u16))));
        f.tail(body);
        f.codes.push(Code { name, params: params.len(), nregs: f.nregs + 1, consts: f.consts.into(), insns: f.insns.into() });
        (f.codes.len() - 1) as u32
    }

    fn inner(&self) -> Name { Rc::new(format!("{}/fn", self.name)) }

    fn temp(&mut self) -> u16 {
        self.top += 1;
        self.nregs = self.nregs.max(self.top);
        (self.top - 1) as u16
    }

    fn konst(&mut self, v: Value) -> Arg {
        self.consts.push(lower(self.mem, &v));
        Arg::Const((self.consts.len() - 1) as u16)
    }

    fn lookup(&self, n: &Name) -> Option<Arg> {
        self.scope.iter().rev().find(|(m, _)| Rc::ptr_eq(m, n)).map(|(_, a)| a.clone())
    }

    fn arg(&mut self, t: &Term) -> Arg {
        let known = match t {
            Term::Lit(v) => return self.konst(v.clone()),
            Term::Var(n) => self.lookup(n),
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

    fn into(&mut self, t: &Term, dst: u16) {
        let mark = self.top;
        self.emit(t, dst);
        self.top = mark;
    }

    fn emit(&mut self, t: &Term, dst: u16) {
        let insn = match t {
            Term::Lit(v) => Insn::Load { dst, src: self.konst(v.clone()) },
            Term::Var(n) => match self.lookup(n) {
                Some(src) => Insn::Load { dst, src },
                None => Insn::Fail(n.clone()),
            },
            Term::Fn(ps, body) => {
                let name = self.inner();
                self.closure_into(name, ps, body, dst);
                return;
            }
            Term::Let(ns, inits, body) => { let mark = self.binds(ns, inits); self.into(body, dst); self.scope.truncate(mark); return }
            Term::If(c, a, b) => {
                let jf = self.branch(c);
                self.into(a, dst);
                let j = self.jump(Insn::Jump { to: 0 });
                self.patch(jf);
                self.into(b, dst);
                self.patch(j);
                return;
            }
            Term::App(xs) => {
                let start = self.top as u16;
                let f = self.arg(&xs[0]);
                Insn::Call { dst, f, args: self.args(&xs[1..]), dead: start..self.top as u16 }
            }
            Term::Op(i, xs) => {
                let mut args = self.args(xs);
                let shape = ops::OPS[*i].3;
                if let ops::Shape::Int(_) = shape && COMMUTATIVE.contains(&ops::OPS[*i].0) && let [Arg::Const(_), Arg::Reg(_)] = args[..] { args.swap(0, 1) }
                let imm = match &args[..] {
                    [_, Arg::Const(k)] => match self.consts[*k as usize] { w if w.is_small() => Some(w.small_of()), _ => None },
                    _ => None,
                };
                let op = *i as u16;
                match (shape, &args[..], imm) {
                    (ops::Shape::Int(f), [Arg::Reg(a), Arg::Reg(b)], _) => Insn::IntRR { op, f, dst, a: *a, b: *b },
                    (ops::Shape::Int(f), [Arg::Reg(a), _], Some(imm)) => Insn::IntRI { op, f, dst, a: *a, imm },
                    (ops::Shape::Load, [p, i], _) => Insn::Get { dst, p: p.clone(), i: i.clone() },
                    (ops::Shape::Store, [p, i, v], _) => Insn::Put { dst, p: p.clone(), i: i.clone(), v: v.clone() },
                    (ops::Shape::Flt(f), [a, b], _) => Insn::Flt2 { op, f, dst, a: a.clone(), b: b.clone() },
                    _ => Insn::Prim { op, dst, args },
                }
            }
            Term::Reset(body) => Insn::Reset { dst, f: self.closure(&[], body) },
            Term::Shift(k, body) => Insn::Shift { dst, f: self.closure(std::slice::from_ref(k), body) },
        };
        self.insns.push(insn);
    }

    fn branch(&mut self, c: &Term) -> usize {
        if let Term::Op(i, xs) = c && let ops::Shape::Int(f) = ops::OPS[*i].3 {
            let args = self.args(xs);
            return self.jump(Insn::Br { op: *i as u16, f, a: args[0].clone(), b: args[1].clone(), to: 0 });
        }
        let c = self.arg(c);
        self.jump(Insn::JumpIfFalse { c, to: 0 })
    }

    fn tail(&mut self, t: &Term) {
        match t {
            Term::If(c, a, b) => {
                let jf = self.branch(c);
                self.tail(a);
                self.patch(jf);
                self.tail(b);
            }
            Term::Let(ns, inits, body) => { let mark = self.binds(ns, inits); self.tail(body); self.scope.truncate(mark) }
            Term::App(xs) => {
                let f = self.arg(&xs[0]);
                let args = self.args(&xs[1..]);
                self.insns.push(Insn::TailCall { f, args });
            }
            _ => { let a = self.arg(t); self.insns.push(Insn::Ret(a)) }
        }
    }

    fn jump(&mut self, insn: Insn) -> usize {
        self.insns.push(insn);
        self.insns.len() - 1
    }

    fn patch(&mut self, at: usize) {
        let here = self.insns.len();
        if let Insn::Jump { to } | Insn::JumpIfFalse { to, .. } | Insn::Br { to, .. } = &mut self.insns[at] {
            *to = here
        }
    }

    fn binds(&mut self, names: &[Name], inits: &[Rc<Term>]) -> usize {
        let mark = self.scope.len();
        let regs: Vec<u16> = names.iter().map(|_| self.temp()).collect();
        self.scope.extend(names.iter().zip(&regs).map(|(n, &r)| (n.clone(), Arg::Reg(r))));
        let frees: Vec<Vec<Name>> = inits.iter().map(|x| free_vars(x, &[])).collect();
        for (j, ((n, &r), init)) in names.iter().zip(&regs).zip(inits).enumerate() {
            if !matches!(&**init, Term::Fn(..)) && frees[..=j].iter().any(|f| f.iter().any(|m| Rc::ptr_eq(m, n))) {
                let src = self.konst(Value::Nil);
                self.insns.push(Insn::Load { dst: r, src });
            }
        }
        let pairs = || inits.iter().zip(&regs).map(|(init, &r)| (&**init, r));
        let mut patches = Vec::new();
        for ((init, r), n) in pairs().zip(names) {
            if let Term::Fn(ps, body) = init {
                patches.push((r, self.closure_into(n.clone(), ps, body, r)));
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

    fn patch_all(&mut self, patches: &[(u16, Vec<(u16, u16)>)]) {
        for (clo, slots) in patches {
            self.insns.extend(slots.iter().map(|&(slot, src)| Insn::Patch { clo: *clo, slot, src }));
        }
    }

    fn closure_into(&mut self, name: Name, params: &[Name], body: &Term, dst: u16) -> Vec<(u16, u16)> {
        let free = free_vars(body, params);
        let caps: Vec<(Name, Arg)> = free.into_iter().filter_map(|n| self.lookup(&n).map(|a| (n, a))).collect();
        let from_regs = caps.iter().enumerate().filter_map(|(s, (_, a))| if let Arg::Reg(r) = a { Some((s as u16, *r)) } else { None }).collect();
        let names: Vec<Name> = caps.iter().map(|(n, _)| n.clone()).collect();
        let code = Fun::code(self.codes, self.mem, name, params, &names, body);
        let caps = caps.into_iter().map(|(_, a)| a).collect();
        self.insns.push(Insn::Make { dst, code, caps });
        from_regs
    }

    fn closure(&mut self, params: &[Name], body: &Term) -> Arg {
        let dst = self.temp();
        let name = self.inner();
        self.closure_into(name, params, body, dst);
        Arg::Reg(dst)
    }
}

#[derive(Default)]
struct ByAddr(u64);
impl std::hash::Hasher for ByAddr {
    fn finish(&self) -> u64 { self.0 }
    fn write(&mut self, _: &[u8]) { unreachable!("only addresses are hashed") }
    fn write_usize(&mut self, n: usize) { self.0 = (n as u64 >> 3).wrapping_mul(0x9E37_79B9_7F4A_7C15); }
}
type Names<V> = std::collections::HashMap<*const String, V, std::hash::BuildHasherDefault<ByAddr>>;

fn free_vars(t: &Term, params: &[Name]) -> Vec<Name> {
    let mut bound: Names<u32> = Names::default();
    let mut seen: Names<()> = Names::default();
    let mut out = Vec::new();
    under(&mut bound, params, |b| walk(t, b, &mut seen, &mut out));
    out
}

fn walk(t: &Term, bound: &mut Names<u32>, seen: &mut Names<()>, out: &mut Vec<Name>) {
    match t {
        Term::Lit(_) => {}
        Term::Var(n) => {
            if !bound.contains_key(&Rc::as_ptr(n)) && seen.insert(Rc::as_ptr(n), ()).is_none() {
                out.push(n.clone());
            }
        }
        Term::Fn(ps, body) => under(bound, ps, |b| walk(body, b, seen, out)),
        Term::Let(ns, inits, body) => under(bound, ns, |b| {
            inits.iter().for_each(|x| walk(x, b, seen, out));
            walk(body, b, seen, out);
        }),
        Term::If(c, a, b) => [c, a, b].into_iter().for_each(|x| walk(x, bound, seen, out)),
        Term::Reset(b) => walk(b, bound, seen, out),
        Term::Shift(k, b) => under(bound, std::slice::from_ref(k), |bd| walk(b, bd, seen, out)),
        Term::App(xs) | Term::Op(_, xs) => xs.iter().for_each(|x| walk(x, bound, seen, out)),
    }
}

fn under(bound: &mut Names<u32>, names: &[Name], f: impl FnOnce(&mut Names<u32>)) {
    names.iter().for_each(|n| *bound.entry(Rc::as_ptr(n)).or_insert(0) += 1);
    f(bound);
    for n in names {
        let p = Rc::as_ptr(n);
        if let Some(c) = bound.get_mut(&p) {
            *c -= 1;
            if *c == 0 {
                bound.remove(&p);
            }
        }
    }
}
