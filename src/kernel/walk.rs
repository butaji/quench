use std::cell::{Cell, RefCell};

use super::mem::{self, CLO_CAPS, CLO_CODE, Fault, K_CLO, K_PAIR, K_STR, Mem, S_ALLOCATED, S_IN_REFILL, S_REFILL, S_REGS_TOP, W};
use super::ops::OPS;
use super::{items_to, name, show};

enum N { K(W), L(usize), C(usize), Fail(W), Fn(usize, Box<[N]>), If(Box<[N; 3]>), App(Box<[N]>), Op(usize, Box<[N]>),
    Let(usize, Box<[N]>, Box<[(usize, usize, usize)]>, Box<N>) }

struct Code { params: usize, slots: usize, body: N }
struct Scope { names: Vec<W>, caps: Vec<W>, slots: usize }

struct Comp<'m> { mem: &'m Mem, codes: Vec<Code>, scopes: Vec<Scope> }

/// The walker reads QC forms straight from words: a name is one word per text, so a variable is found by its word.
impl Comp<'_> {
    fn var(&mut self, d: usize, x: W) -> Option<N> {
        let s = &self.scopes[d];
        if let Some(i) = s.names.iter().rposition(|n| *n == x) { return Some(N::L(i)) }
        if let Some(i) = s.caps.iter().position(|n| *n == x) { return Some(N::C(i)) }
        self.var(d.checked_sub(1)?, x)?;
        let s = &mut self.scopes[d];
        s.caps.push(x);
        Some(N::C(s.caps.len() - 1))
    }

    fn func(&mut self, ps: &[W], body: W) -> Result<N, String> {
        self.scopes.push(Scope { names: ps.to_vec(), caps: Vec::new(), slots: ps.len() });
        let body = self.term(body)?;
        let s = self.scopes.pop().expect("a scope per function");
        self.codes.push(Code { params: ps.len(), slots: s.slots, body });
        let caps = s.caps.iter().map(|&x| self.var(self.scopes.len() - 1, x).expect("a capture is bound outside")).collect();
        Ok(N::Fn(self.codes.len() - 1, caps))
    }

    fn terms(&mut self, ts: &[W]) -> Result<Box<[N]>, String> { ts.iter().map(|&t| self.term(t)).collect() }

    fn form(&self, xs: &[W]) -> W { xs.iter().rev().fold(W::NIL, |d, &a| self.mem.static_pair(a, d)) }
    fn sym(&self, s: &str) -> W { self.mem.static_str(s.as_bytes()) }
    fn fun(&self, x: &str, body: W) -> W { self.form(&[self.sym("fn"), self.form(&[self.sym(x)]), body]) }

    fn term(&mut self, v: W) -> Result<N, String> {
        if self.mem.is(v, K_STR) { return Ok(self.var(self.scopes.len() - 1, v).unwrap_or(N::Fail(v))) }
        if !self.mem.is(v, K_PAIR) { return Ok(N::K(v)) }
        let (form, tail) = items_to(v);
        if tail != W::NIL { return Err("a form is a proper list".into()) }
        match (name(form[0]), &form[1..]) {
            (Some("fn"), &[ps, body]) => { let ps = names(ps, "the parameters are not a list")?; self.func(&ps, body) }
            (Some("let"), &[binds, body]) => self.bind(binds, body),
            (Some("if"), &[c, a, b]) => Ok(N::If(Box::new([self.term(c)?, self.term(a)?, self.term(b)?]))),
            (Some("quote"), &[d]) => Ok(N::K(d)),
            (Some("reset"), &[body]) => { let t = self.form(&[self.sym("%seg-run"), self.fun("%u", body)]); self.term(t) }
            (Some("shift"), &[k, body]) if self.mem.is(k, K_STR) && uses(k, body) => {
                let resume = self.fun("%v", self.form(&[self.sym("%seg-resume"), self.sym("%kont"), self.sym("%v")]));
                let t = self.form(&[self.sym("%seg-suspend"), self.fun("%kont", self.form(&[self.sym("let"), self.form(&[self.form(&[k, resume])]), body]))]);
                self.term(t)
            }
            (Some("shift"), &[k, body]) if self.mem.is(k, K_STR) => { let t = self.form(&[self.sym("%seg-exit"), self.fun("%u", body)]); self.term(t) }
            (Some(form @ ("fn" | "let" | "if" | "quote" | "reset" | "shift")), _) => Err(format!("malformed {form}")),
            (Some(op @ ("%seg-mark" | "%seg-exit" | "%seg-run" | "%seg-bind" | "%seg-suspend" | "%seg-resume")), args) => { let t = self.form(&[&[self.sym(&op[1..])], args].concat()); self.term(t) }
            (Some(op), args) if op.starts_with('%') => {
                let i = super::ops::find(op).ok_or_else(|| format!("unknown op {op}"))?;
                let arity = super::ops::ARITY[i];
                if arity != args.len() { return Err(format!("{op} takes {arity} operands, got {}", args.len())) }
                Ok(N::Op(i, self.terms(args)?))
            }
            _ => Ok(N::App(self.terms(&form)?)),
        }
    }

    fn bind(&mut self, binds: W, body: W) -> Result<N, String> {
        let (pairs, tail) = items_to(binds);
        if tail != W::NIL { return Err("malformed let".into()) }
        let (xs, es): (Vec<W>, Vec<W>) = pairs.iter().map(|&p| match items_to(p) {
            (b, W::NIL) if b.len() == 2 && self.mem.is(b[0], K_STR) => Ok((b[0], b[1])),
            _ => Err(format!("malformed let binding {}", show(p))),
        }).collect::<Result<Vec<_>, String>>()?.into_iter().unzip();
        let first = self.scopes.last().map_or(0, |s| s.names.len());
        let s = self.scopes.last_mut().expect("a scope");
        s.names.extend(&xs);
        s.slots = s.slots.max(s.names.len());
        let inits = self.terms(&es)?;
        let mut patches = Vec::new();
        for (i, e) in inits.iter().enumerate() {
            if let N::Fn(_, caps) = e {
                patches.extend(caps.iter().enumerate().filter_map(|(j, c)| match c { N::L(s) if (first..first + xs.len()).contains(s) => Some((i, j, *s)), _ => None }));
            }
        }
        let body = self.term(body)?;
        self.scopes.last_mut().expect("a scope").names.truncate(first);
        Ok(N::Let(first, inits, patches.into(), Box::new(body)))
    }
}

fn names(ps: W, what: &str) -> Result<Vec<W>, String> {
    match items_to(ps) { (xs, W::NIL) if xs.iter().all(|&x| name(x).is_some()) => Ok(xs), (_, W::NIL) => Err("parameter is not a symbol".into()), _ => Err(what.into()) }
}

fn uses(k: W, v: W) -> bool { v == k || super::pair(v) && (uses(k, mem::get(v, mem::PAIR_CAR)) || uses(k, mem::get(v, mem::PAIR_CDR))) }

struct Prog { codes: Vec<Code> }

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
        let r = OPS[i].1(m, &v[..n]);
        if FAILED.get() { FAILED.set(false); return Err(ERR.with(|e| e.borrow_mut().take()).unwrap_or_default()) }
        match r { Ok(w) => return Ok(w), Err(Fault::Error(e)) => return Err(e), Err(Fault::Refill(b)) => refill(p, m, b)? }
    }
}

fn enter(p: &Prog, m: &Mem, fb: *mut W, n: usize) -> Result<&'static Code, String> {
    let f = unsafe { *fb.sub(1) };
    let code: Option<&'static Code> = m.is(f, K_CLO).then(|| unsafe { &*(&p.codes[mem::get(f, CLO_CODE).payload() as usize] as *const Code) });
    let Some(code) = code.filter(|c| c.params == n) else { return Err(super::native::fault_text(mem::layout("F-FN") | (n as u64) << 4, f)) };
    for i in n..code.slots { unsafe { *fb.add(i) = W::NIL } }
    set_top(m, unsafe { fb.add(code.slots) });
    Ok(code)
}

fn call(p: &Prog, m: &Mem, fb: *mut W, n: usize) -> Result<W, String> {
    let code = enter(p, m, fb, n)?;
    let v = eval(p, m, &code.body, fb, true)?;
    set_top(m, unsafe { fb.sub(1) });
    Ok(v)
}

fn eval(p: &Prog, m: &Mem, mut n: &N, fb: *mut W, tail: bool) -> Result<W, String> {
    let at = |r: &N| match r { N::L(i) => unsafe { *fb.add(*i) }, N::C(i) => mem::get(unsafe { *fb.sub(1) }, CLO_CAPS + i), _ => unreachable!("a capture is a slot") };
    loop {
        match n {
            N::K(w) => return Ok(*w),
            N::L(_) | N::C(_) => return Ok(at(n)),
            N::Fail(x) => return Err(format!("unbound {}", show(*x))),
            N::Fn(k, caps) => {
                let c = alloc(p, m, 1 + caps.len())?;
                mem::set(c, CLO_CODE, W::uint(*k as u64));
                for (j, r) in caps.iter().enumerate() { mem::set(c, CLO_CAPS + j, at(r)) }
                return Ok(c);
            }
            N::If(b) => n = if eval(p, m, &b[0], fb, false)?.truthy() { &b[1] } else { &b[2] },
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
                for a in args.iter() { let v = eval(p, m, a, fb, false)?; push(m, v) }
                let r = op(p, m, *i, base, args.len())?;
                // An op that moves the roots top itself (%regs-top!) keeps its top.
                if top(m) == unsafe { base.add(args.len()) } { set_top(m, base) }
                return Ok(r);
            }
            N::App(ts) => {
                let base = top(m);
                for t in ts.iter() { let v = eval(p, m, t, fb, false)?; push(m, v) }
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

pub fn run(form: W, mem: Mem, say: fn(W) -> String) -> Result<String, String> {
    let mut c = Comp { mem: &mem, codes: Vec::new(), scopes: vec![Scope { names: Vec::new(), caps: Vec::new(), slots: 0 }] };
    let N::Fn(k, _) = c.func(&[], form)? else { unreachable!("a program is a function") };
    let p = Prog { codes: c.codes };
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
    r.map(say)
}
