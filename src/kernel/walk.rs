use std::cell::{Cell, RefCell};

use super::mem::{self, CLO_CAPS, CLO_CODE, Fault, K_CLO, Mem, S_ALLOCATED, S_IN_REFILL, S_REFILL, S_REGS_TOP, W};
use super::ops::OPS;
use super::{Name, Term, Value, lift, lower, show_w};

enum N { K(W), L(usize), C(usize), Fail(Name), Fn(usize, Box<[N]>), If(Box<[N; 3]>), App(Box<[N]>), Op(usize, Box<[N]>),
    Let(usize, Box<[N]>, Box<[(usize, usize, usize)]>, Box<N>) }

struct Code { name: Name, params: usize, slots: usize, body: N }
struct Scope { names: Vec<Name>, caps: Vec<Name>, slots: usize }

struct Comp<'m> { mem: &'m mut Mem, codes: Vec<Code>, scopes: Vec<Scope> }

impl Comp<'_> {
    fn var(&mut self, d: usize, x: &Name) -> Option<N> {
        let s = &self.scopes[d];
        if let Some(i) = s.names.iter().rposition(|n| n == x) { return Some(N::L(i)) }
        if let Some(i) = s.caps.iter().position(|n| n == x) { return Some(N::C(i)) }
        self.var(d.checked_sub(1)?, x)?;
        let s = &mut self.scopes[d];
        s.caps.push(x.clone());
        Some(N::C(s.caps.len() - 1))
    }

    fn func(&mut self, name: &Name, ps: &[Name], body: &Term) -> N {
        self.scopes.push(Scope { names: ps.to_vec(), caps: Vec::new(), slots: ps.len() });
        let body = self.term(body, name);
        let s = self.scopes.pop().expect("a scope per function");
        self.codes.push(Code { name: name.clone(), params: ps.len(), slots: s.slots, body });
        let caps = s.caps.iter().map(|x| self.var(self.scopes.len() - 1, x).expect("a capture is bound outside")).collect();
        N::Fn(self.codes.len() - 1, caps)
    }

    fn terms(&mut self, ts: &[std::rc::Rc<Term>], name: &Name) -> Box<[N]> { ts.iter().map(|t| self.term(t, name)).collect() }

    fn term(&mut self, t: &Term, name: &Name) -> N {
        match t {
            Term::Lit(v) => N::K(lower(self.mem, v, &mut std::collections::HashMap::new())),
            Term::Var(x) => self.var(self.scopes.len() - 1, x).unwrap_or_else(|| N::Fail(x.clone())),
            Term::Fn(ps, b) => self.func(name, ps, b),
            Term::If(c, a, b) => N::If(Box::new([self.term(c, name), self.term(a, name), self.term(b, name)])),
            Term::App(ts) => N::App(self.terms(ts, name)),
            Term::Op(i, ts) => N::Op(*i, self.terms(ts, name)),
            Term::Let(xs, es, b) => {
                let first = self.scopes.last().map_or(0, |s| s.names.len());
                let s = self.scopes.last_mut().expect("a scope");
                s.names.extend(xs.iter().cloned());
                s.slots = s.slots.max(s.names.len());
                let inits: Box<[N]> = xs.iter().zip(es.iter()).map(|(x, e)| self.term(e, x)).collect();
                let mut patches = Vec::new();
                for (i, e) in inits.iter().enumerate() {
                    if let N::Fn(_, caps) = e {
                        patches.extend(caps.iter().enumerate().filter_map(|(j, c)| match c { N::L(s) if (first..first + xs.len()).contains(s) => Some((i, j, *s)), _ => None }));
                    }
                }
                let body = self.term(b, name);
                self.scopes.last_mut().expect("a scope").names.truncate(first);
                N::Let(first, inits, patches.into(), Box::new(body))
            }
        }
    }
}

struct Prog { codes: Vec<Code>, counts: Option<RefCell<Vec<(u64, u64)>>>, left: Cell<u64> }

thread_local! {
    static CTX: Cell<(*const Prog, *const Mem)> = const { Cell::new((std::ptr::null(), std::ptr::null())) };
    static ERR: RefCell<Option<String>> = const { RefCell::new(None) };
    static FAILED: Cell<bool> = const { Cell::new(false) };
}

fn top(m: &Mem) -> *mut W { m.st(S_REGS_TOP).payload() as *mut W }
fn set_top(m: &Mem, t: *mut W) { m.set_st(S_REGS_TOP, W::uint(t as u64)) }
fn push(m: &Mem, w: W) { let t = top(m); unsafe { *t = w; set_top(m, t.add(1)) } }

fn refill(p: &Prog, m: &Mem, bytes: u64) -> Result<(), String> {
    let at = top(m);
    push(m, m.st(S_REFILL));
    push(m, W::uint(bytes));
    call(p, m, unsafe { at.add(1) }, 1)?;
    set_top(m, at);
    if m.st(S_IN_REFILL).payload() != 0 { return Err("the heap reserve is spent".into()) }
    Ok(())
}

fn alloc(p: &Prog, m: &Mem, size: usize) -> Result<W, String> {
    loop {
        match m.alloc(K_CLO, size) { Ok(w) => return Ok(w), Err(Fault::Error(e)) => return Err(e), Err(Fault::Refill(b)) => refill(p, m, b)? }
    }
}

fn op(p: &Prog, m: &Mem, i: usize, at: *mut W, n: usize) -> Result<W, String> {
    loop {
        let mut v = [W::NIL; 3];
        v[..n].copy_from_slice(unsafe { std::slice::from_raw_parts(at, n) });
        let r = OPS[i].2(m, &v[..n]);
        if FAILED.get() { FAILED.set(false); return Err(ERR.with(|e| e.borrow_mut().take()).unwrap_or_default()) }
        match r { Ok(w) => return Ok(w), Err(Fault::Error(e)) => return Err(e), Err(Fault::Refill(b)) => refill(p, m, b)? }
    }
}

fn enter(p: &Prog, m: &Mem, fb: *mut W, n: usize) -> Result<&'static Code, String> {
    let f = unsafe { *fb.sub(1) };
    if !m.is(f, K_CLO) { return Err(format!("cannot apply {} to {n} operands", show_w(f))) }
    let k = mem::get(f, CLO_CODE).payload() as usize;
    let code: &'static Code = unsafe { &*(&p.codes[k] as *const Code) };
    if code.params != n { return Err(format!("cannot apply {} to {n} operands", show_w(f))) }
    for i in n..code.slots { unsafe { *fb.add(i) = W::NIL } }
    set_top(m, unsafe { fb.add(code.slots) });
    if let Some(c) = &p.counts { c.borrow_mut()[k].1 += 1 }
    Ok(code)
}

fn call(p: &Prog, m: &Mem, fb: *mut W, n: usize) -> Result<W, String> {
    let code = enter(p, m, fb, n)?;
    let v = eval(p, m, &code.body, fb, true)?;
    set_top(m, unsafe { fb.sub(1) });
    Ok(v)
}

fn tick(p: &Prog, fb: *mut W) -> Result<(), String> {
    let Some(c) = &p.counts else { return Ok(()) };
    c.borrow_mut()[mem::get(unsafe { *fb.sub(1) }, CLO_CODE).payload() as usize].0 += 1;
    p.left.set(p.left.get().checked_sub(1).ok_or("the step limit was reached")?);
    Ok(())
}

fn arg(p: &Prog, m: &Mem, n: &N, fb: *mut W) -> Result<W, String> {
    match n {
        N::K(w) => Ok(*w),
        N::L(i) => Ok(unsafe { *fb.add(*i) }),
        N::C(i) => Ok(mem::get(unsafe { *fb.sub(1) }, CLO_CAPS + i)),
        _ => eval(p, m, n, fb, false),
    }
}

fn eval(p: &Prog, m: &Mem, mut n: &N, fb: *mut W, tail: bool) -> Result<W, String> {
    let at = |r: &N| match r { N::L(i) => unsafe { *fb.add(*i) }, N::C(i) => mem::get(unsafe { *fb.sub(1) }, CLO_CAPS + i), _ => unreachable!("a capture is a slot") };
    loop {
        tick(p, fb)?;
        match n {
            N::K(w) => return Ok(*w),
            N::L(_) | N::C(_) => return Ok(at(n)),
            N::Fail(x) => return Err(format!("unbound {x}")),
            N::Fn(k, caps) => {
                let c = alloc(p, m, 1 + caps.len())?;
                mem::set(c, CLO_CODE, W::uint(*k as u64));
                for (j, r) in caps.iter().enumerate() { mem::set(c, CLO_CAPS + j, at(r)) }
                return Ok(c);
            }
            N::If(b) => n = if arg(p, m, &b[0], fb)?.truthy() { &b[1] } else { &b[2] },
            N::Let(first, inits, patches, body) => {
                let patch = || for &(c, j, s) in patches.iter() { mem::set(unsafe { *fb.add(first + c) }, CLO_CAPS + j, unsafe { *fb.add(s) }) };
                for fns in [true, false] {
                    for (i, e) in inits.iter().enumerate().filter(|(_, e)| matches!(e, N::Fn(..)) == fns) { let v = eval(p, m, e, fb, false)?; unsafe { *fb.add(first + i) = v } if !fns { patch() } }
                    if fns { patch() }
                }
                n = body;
            }
            N::Op(i, args) => {
                let base = top(m);
                for a in args.iter() { let v = arg(p, m, a, fb)?; push(m, v) }
                let r = op(p, m, *i, base, args.len())?;
                set_top(m, base);
                return Ok(r);
            }
            N::App(ts) => {
                let base = top(m);
                for t in ts.iter() { let v = arg(p, m, t, fb)?; push(m, v) }
                if !tail { return call(p, m, unsafe { base.add(1) }, ts.len() - 1) }
                unsafe { std::ptr::copy(base, fb.sub(1), ts.len()) };
                n = &enter(p, m, fb, ts.len() - 1)?.body;
            }
        }
    }
}

extern "C" fn apply1(f: u64, x: u64) -> u64 {
    let (p, m) = CTX.get();
    let (p, m) = unsafe { (&*p, &*m) };
    let at = top(m);
    push(m, W(f));
    push(m, W(x));
    let r = call(p, m, unsafe { at.add(1) }, 1);
    set_top(m, at);
    r.unwrap_or_else(|e| { ERR.with(|s| *s.borrow_mut() = Some(e)); FAILED.set(true); W::NIL }).0
}

pub fn run(t: &Term, mut mem: Mem, counts: Option<&mut Vec<(Name, u64, u64)>>, limit: u64) -> Result<Value, String> {
    let main = super::intern("main");
    let mut c = Comp { mem: &mut mem, codes: Vec::new(), scopes: vec![Scope { names: Vec::new(), caps: Vec::new(), slots: 0 }] };
    let N::Fn(k, _) = c.func(&main, &[], t) else { unreachable!("a program is a function") };
    let p = Prog { counts: counts.as_ref().map(|_| RefCell::new(vec![(0, 0); c.codes.len()])), codes: c.codes, left: Cell::new(limit) };
    let saved = (CTX.replace((&p, &mem)), super::native::bind(&mem, apply1 as *const () as usize));
    let m = &mem;
    let r = alloc(&p, m, 1).and_then(|clo| {
        mem::set(clo, CLO_CODE, W::uint(k as u64));
        let at = top(m);
        push(m, clo);
        call(&p, m, unsafe { at.add(1) }, 0)
    });
    CTX.set(saved.0);
    super::native::bind(saved.1.0, saved.1.1);
    super::ALLOCATED.set(m.st(S_ALLOCATED).payload());
    if let (Some(all), Some(c)) = (counts, &p.counts) {
        all.extend(p.codes.iter().zip(c.borrow().iter()).filter(|(_, c)| c.0 > 0).map(|(k, &(n, e))| (k.name.clone(), n, e)));
    }
    r.map(lift)
}
