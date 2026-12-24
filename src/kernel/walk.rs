use std::cell::{Cell, RefCell};

use super::mem::{self, CLO_CAPS, CLO_CODE, Fault, K_CLO, K_PAIR, K_STR, Mem, PAIR_CAR, PAIR_CDR, S_ALLOCATED, S_IN_REFILL, S_REFILL, S_REGS_TOP, TAG_CONST, TAG_MIN, TAG_SHIFT, W};
use crate::qs::code::Arena;
use crate::qs::ir::{Block, Conv, EQ, Edge, Func, Ins, NO, Op, UGE, ULT, V};
use super::ops::OPS;
use super::{items_to, name, show};

enum N { K(W), L(usize), C(usize), Fail(W), Fn(usize, Box<[N]>), If(Box<[N; 3]>), App(Box<[N]>), Op(usize, Box<[N]>),
    Let(usize, Box<[N]>, Box<[(usize, usize, usize)]>, Box<N>) }

struct Code { params: usize, slots: usize, body: N }
struct Scope { names: Vec<W>, caps: Vec<W>, slots: usize }

struct Comp<'m> { mem: &'m Mem, codes: Vec<Code>, scopes: Vec<Scope> }

/// The compiler of last resort, for a text no image knows yet. It reads QC forms straight from words: a name is one word per text, so a variable is found by its word.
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

/// The program that runs: each function's code, or `lazy` until its first call.
struct Prog { codes: Vec<Code>, entries: Vec<Cell<usize>>, arena: RefCell<Arena>, enter: usize }

/// What a call gives that failed: ERR says why.
const FAULT: W = W((TAG_CONST << TAG_SHIFT) | 0xffff);
const INT: i64 = W::uint(0).0 as i64;

thread_local! {
    static CTX: Cell<(*const Prog, *const Mem)> = const { Cell::new((std::ptr::null(), std::ptr::null())) };
    static ERR: RefCell<Option<String>> = const { RefCell::new(None) };
}
fn fault(e: String) -> W { ERR.with(|s| *s.borrow_mut() = Some(e)); FAULT }
fn ctx() -> (&'static Prog, &'static Mem) { let (p, m) = CTX.get(); unsafe { (&*p, &*m) } }

fn top(m: &Mem) -> *mut W { m.st(S_REGS_TOP).payload() as *mut W }
fn set_top(m: &Mem, t: *mut W) { m.set_st(S_REGS_TOP, W::uint(t as u64)) }
fn push(m: &Mem, w: W) { let t = top(m); unsafe { *t = w; set_top(m, t.add(1)) } }

/// Applies the function F to X above the roots.
extern "C" fn apply1(f: W, x: W) -> W {
    let (p, m) = ctx();
    let at = top(m);
    push(m, f);
    push(m, x);
    let go: extern "C" fn(usize, *mut W, usize) -> W = unsafe { std::mem::transmute(p.enter) };
    let r = if m.is(f, K_CLO) { go(unsafe { *(mem::get(f, CLO_CODE).payload() as *const usize) }, unsafe { at.add(1) }, 1) } else { misfit(f, 1) };
    set_top(m, at);
    r
}

/// Does GO, and again after each collection it asks for.
fn retry(m: &Mem, go: impl Fn() -> Result<W, Fault>) -> W {
    loop {
        match go() {
            Ok(w) => return w,
            Err(Fault::Error(e)) => return fault(e),
            Err(Fault::Refill(bytes)) => {
                if apply1(m.st(S_REFILL), W::uint(bytes)) == FAULT { return FAULT }
                if m.st(S_IN_REFILL).payload() != 0 { return fault("the heap reserve is spent".into()) }
            }
        }
    }
}

extern "C" fn op(i: usize, at: *const W, n: usize) -> W { let m = ctx().1; retry(m, || OPS[i].1(m, unsafe { std::slice::from_raw_parts(at, n) })) }
extern "C" fn closure(k: usize, caps: usize) -> W {
    let (p, m) = ctx();
    let c = retry(m, || m.alloc(K_CLO, 1 + caps));
    if c != FAULT { mem::set(c, CLO_CODE, W::uint(&raw const p.entries[k] as u64)); for j in 0..caps { mem::set(c, CLO_CAPS + j, W::NIL) } }
    c
}
/// Writes a capture of a closure that may have outlived a collection since it was made.
extern "C" fn patched(f: W, i: usize, v: W) -> W { ctx().1.put(f, i, v); v }
extern "C" fn misfit(f: W, n: usize) -> W { fault(super::native::fault_text(mem::layout("F-FN") | (n as u64) << 4, f)) }
extern "C" fn unbound(x: W) -> W { fault(format!("unbound {}", show(x))) }
/// The code of the function in F, printed now that it is called.
extern "C" fn first(f: W) -> usize {
    let (p, m) = ctx();
    let cell = mem::get(f, CLO_CODE).payload() as usize;
    let k = (cell - p.entries.as_ptr() as usize) / size_of::<usize>();
    let at = place(&mut p.arena.borrow_mut(), Print::func(&p.codes[k], m), m).unwrap_or_else(|e| panic!("walk: {e}"));
    p.entries[k].set(at);
    at
}

fn place(arena: &mut Arena, f: Func, m: &Mem) -> Result<usize, String> {
    let code = crate::qs::compile(vec![(f, vec!["f".into()])], m.state_addr() as i64, false)?.pop().ok_or("no code")?;
    arena.put(&code.bytes).map_err(|e| e.to_string())
}

/// Prints a function of (FRAME, OPERANDS). Its frame is on the roots: its operands, the names it binds, and what waits for the rest of a form.
struct Print<'m> { f: Func, at: usize, slots: usize, mem: &'m Mem }

impl Print<'_> {
    fn new(params: i64, conv: Conv, slots: usize, mem: &Mem) -> Print<'_> {
        let mut p = Print { f: Func::new(conv), at: 0, slots, mem };
        p.block();
        for k in 0..params { let v = p.f.make(Ins::new(Op::Param, NO, NO, k)); p.f.blocks[0].params.push(v) }
        p
    }
    fn func(c: &Code, mem: &Mem) -> Func {
        let mut p = Print::new(2, Conv::Tail, c.slots, mem);
        let (fail, n, ok, bad) = (p.block(), p.k(c.params as i64), p.block(), p.block());
        p.test(EQ, 1, n, ok, bad);
        p.cold(bad);
        let f = p.load(0, -1);
        let r = p.call(misfit as *const () as usize, &[f, 1]);
        p.act(Op::Ret, r);
        p.start(ok);
        for i in c.params..c.slots { let nil = p.w(W::NIL); p.put(i, nil) }
        if let Some(v) = p.eval(&c.body, 0, true) { p.act(Op::Ret, v); }
        p.cold(fail);
        let e = p.w(FAULT);
        p.act(Op::Ret, e);
        p.f
    }
    fn ins(&mut self, i: Ins) -> V { let v = self.f.make(i); self.f.blocks[self.at].body.push(v); v }
    fn act(&mut self, op: Op, a: V) -> V { self.ins(Ins::new(op, a, NO, 0)) }
    fn v(&mut self, op: Op, a: V, b: V) -> V { self.ins(Ins::new(op, a, b, 0)) }
    fn cmp(&mut self, cc: u8, a: V, b: V) -> V { self.ins(Ins { cc, ..Ins::new(Op::Icmp, a, b, 0) }) }
    fn k(&mut self, k: i64) -> V { self.ins(Ins::new(Op::Const, NO, NO, k)) }
    fn w(&mut self, w: W) -> V { self.k(w.0 as i64) }
    /// Word K of the block at A.
    fn load(&mut self, a: V, k: i64) -> V { self.ins(Ins::new(Op::Load, a, NO, 8 * k)) }
    fn kind(&mut self, a: V) -> V { self.ins(Ins { size: 1, ..Ins::new(Op::Load, a, NO, 0) }) }
    fn store(&mut self, a: V, k: i64, c: V) { self.ins(Ins { c, ..Ins::new(Op::Store, a, NO, 8 * k) }); }
    fn block(&mut self) -> usize { self.f.blocks.push(Block::default()); self.f.blocks.len() - 1 }
    fn start(&mut self, b: usize) { self.at = b }
    fn cold(&mut self, b: usize) { self.at = b; self.f.blocks[b].cold = true }
    /// Block B with one parameter.
    fn join(&mut self, b: usize) -> V { self.at = b; let v = self.f.make(Ins::new(Op::Param, NO, NO, 0)); self.f.blocks[b].params.push(v); v }
    fn put(&mut self, slot: usize, v: V) { self.store(0, slot as i64, v) }
    fn edge(&mut self, to: usize, xs: &[V]) { let args = self.f.list(xs); self.f.blocks[self.at].succ.push(Edge { to: to as u32, args }) }
    fn jump(&mut self, to: usize, xs: &[V]) { self.act(Op::Jump, NO); self.edge(to, xs) }
    fn test(&mut self, cc: u8, a: V, b: V, yes: usize, no: usize) { let t = self.cmp(cc, a, b); self.act(Op::Brif, t); self.edge(yes, &[]); self.edge(no, &[]) }

    /// Tells the collector that the first N slots of the frame are in use.
    fn root(&mut self, n: usize) {
        let up = self.k(INT + 8 * n as i64);
        let (t, st) = (self.v(Op::Add, 0, up), self.k(self.mem.state_addr() as i64));
        self.store(st, S_REGS_TOP as i64, t);
    }
    fn call(&mut self, f: usize, xs: &[V]) -> V { let f = self.k(f as i64); self.enter(Op::CallInd, Conv::Host, f, xs) }
    fn enter(&mut self, op: Op, conv: Conv, a: V, xs: &[V]) -> V { let args = self.f.list(xs); self.ins(Ins { conv, args, ..Ins::new(op, a, NO, 0) }) }
    /// The value V of a call, unless it is a fault: the function ends with that.
    fn sound(&mut self, v: V) -> V {
        let (bad, on) = (self.w(FAULT), self.block());
        self.test(EQ, v, bad, 1, on);
        self.start(on);
        v
    }

    fn atom(n: &N) -> bool { matches!(n, N::K(_) | N::L(_) | N::C(_)) }
    fn slot(&mut self, n: &N) -> V {
        match n {
            N::K(w) => self.w(*w),
            N::L(i) => self.load(0, *i as i64),
            N::C(i) => { let f = self.load(0, -1); self.load(f, (CLO_CAPS + i) as i64) }
            _ => unreachable!("a capture is a slot"),
        }
    }
    /// Evaluates TS into the frame from D on, and gives their values as far as they are known after the last.
    fn lay(&mut self, ts: &[N], d: usize) {
        for (j, t) in ts.iter().enumerate() { let v = self.value(t, d + j); self.put(self.slots + d + j, v) }
    }
    fn value(&mut self, n: &N, d: usize) -> V { self.eval(n, d, false).expect("a value") }

    /// The value of N with D slots of the frame waiting, or none when a call in tail position took the function's place.
    fn eval(&mut self, n: &N, d: usize, tail: bool) -> Option<V> {
        match n {
            N::K(_) | N::L(_) | N::C(_) => Some(self.slot(n)),
            N::Fail(x) => { let x = self.w(*x); let r = self.call(unbound as *const () as usize, &[x]); Some(self.sound(r)) }
            N::Fn(k, caps) => {
                self.root(self.slots + d);
                let (k, n) = (self.k(*k as i64), self.k(caps.len() as i64));
                let c = self.call(closure as *const () as usize, &[k, n]);
                self.sound(c);
                for (j, r) in caps.iter().enumerate() { let v = self.slot(r); self.store(c, (CLO_CAPS + j) as i64, v) }
                Some(c)
            }
            N::If(b) => {
                let (yes, no, join) = (self.block(), self.block(), self.block());
                self.branch(&b[0], d, yes, no);
                let mut joined = false;
                for (at, e) in [(yes, &b[1]), (no, &b[2])] { self.start(at); if let Some(v) = self.eval(e, d, tail) { self.jump(join, &[v]); joined = true } }
                joined.then(|| self.join(join))
            }
            N::Let(first, inits, patches, body) => {
                for fns in [true, false] {
                    for (i, e) in inits.iter().enumerate().filter(|(_, e)| matches!(e, N::Fn(..)) == fns) {
                        let v = self.value(e, d);
                        self.put(first + i, v);
                        if !fns { self.patch(*first, patches.iter().filter(|p| p.2 == first + i)) }
                    }
                    if fns { self.patch(*first, patches.iter()) }
                }
                self.eval(body, d, tail)
            }
            N::Op(i, args) => Some(self.op(*i, args, d)),
            N::App(ts) => {
                self.lay(ts, d);
                let (at, n) = (self.slots + d, ts.len() - 1);
                let f = self.load(0, at as i64);
                let (yes, no, on) = (self.block(), self.block(), self.block());
                let raise = self.k(1 << TAG_SHIFT);
                self.test(ULT, f, raise, yes, no);
                self.cold(no);
                let count = self.k(n as i64);
                let r = self.call(misfit as *const () as usize, &[f, count]);
                self.act(Op::Ret, r);
                self.start(yes);
                let (kind, clo) = (self.kind(f), self.k(K_CLO as i64));
                self.test(EQ, kind, clo, on, no);
                self.start(on);
                let (cell, int, count) = (self.load(f, CLO_CODE as i64), self.k(INT), self.k(n as i64));
                let cell = self.v(Op::Xor, cell, int);
                let code = self.load(cell, 0);
                if tail {
                    let vs: Vec<V> = (0..=n).map(|j| self.load(0, (at + j) as i64)).collect();
                    for (j, v) in vs.into_iter().enumerate() { self.store(0, j as i64 - 1, v) }
                    self.enter(Op::Tail, Conv::Tail, code, &[0, count]);
                    return None
                }
                let up = self.k(8 * (at as i64 + 1));
                let frame = self.v(Op::Add, 0, up);
                let r = self.enter(Op::CallInd, Conv::Tail, code, &[frame, count]);
                Some(self.sound(r))
            }
        }
    }

    /// Puts names bound with functions into those functions, once each has its value.
    fn patch<'a>(&mut self, first: usize, ps: impl Iterator<Item = &'a (usize, usize, usize)>) {
        for &(c, j, s) in ps { let (f, v) = (self.slot(&N::L(first + c)), self.slot(&N::L(s))); let j = self.k((CLO_CAPS + j) as i64); self.call(patched as *const () as usize, &[f, j, v]); }
    }

    fn branch(&mut self, c: &N, d: usize, yes: usize, no: usize) {
        if let N::If(b) = c {
            let (a, o) = (self.block(), self.block());
            self.branch(&b[0], d, a, o);
            for (at, e) in [(a, &b[1]), (o, &b[2])] { self.start(at); self.branch(e, d, yes, no) }
            return
        }
        if let N::K(w) = c { return self.jump(if w.truthy() { yes } else { no }, &[]) }
        let v = self.value(c, d);
        for falsy in [W::ZERO, W::FALSE] { let (k, on) = (self.w(falsy), self.block()); self.test(EQ, v, k, no, on); self.start(on) }
        self.jump(yes, &[]);
    }

    /// The operation I: what is usual in place, the rest in `op`.
    fn op(&mut self, i: usize, args: &[N], d: usize) -> V {
        let (at, n) = (self.slots + d, args.len());
        let xs: Vec<V> = if args.iter().all(Self::atom) { args.iter().map(|a| self.slot(a)).collect() } else {
            for (j, a) in args.iter().enumerate() {
                let v = self.value(a, d + j);
                if j + 1 == n {
                    let mut xs: Vec<V> = (at..at + j).map(|k| self.load(0, k as i64)).collect();
                    xs.push(v);
                    return self.op_of(i, xs, at)
                }
                self.put(at + j, v)
            }
            Vec::new()
        };
        self.op_of(i, xs, at)
    }
    fn op_of(&mut self, i: usize, xs: Vec<V>, at: usize) -> V {
        let (slow, join) = (self.block(), self.block());
        let quick = self.quick(OPS[i].0, &xs, slow);
        if let Some(v) = quick { self.jump(join, &[v]) } else { self.jump(slow, &[]) }
        if quick.is_some() { self.cold(slow) } else { self.start(slow) }
        for (j, &x) in xs.iter().enumerate() { self.put(at + j, x) }
        self.root(at + xs.len());
        let up = self.k(8 * at as i64);
        let (i, args, n) = (self.k(i as i64), self.v(Op::Add, 0, up), self.k(xs.len() as i64));
        let r = self.call(op as *const () as usize, &[i, args, n]);
        self.sound(r);
        self.jump(join, &[r]);
        self.join(join)
    }
    fn truth(&mut self, cc: u8, a: V, b: V) -> V { let (t, int) = (self.cmp(cc, a, b), self.k(INT)); let t = self.act(Op::Same, t); self.v(Op::Or, t, int) }
    fn need(&mut self, cc: u8, a: V, b: V, slow: usize) { let on = self.block(); self.test(cc, a, b, on, slow); self.start(on) }
    fn quick(&mut self, name: &str, xs: &[V], slow: usize) -> Option<V> {
        let ints = |p: &mut Self| {
            let (both, int, by) = (p.v(Op::And, xs[0], xs[1]), p.k(INT), p.k(64 - TAG_SHIFT as i64));
            p.need(UGE, both, int, slow);
            [xs[0], xs[1]].map(|x| p.v(Op::Shl, x, by))
        };
        match name {
            "%car" | "%cdr" => {
                let (raise, pair) = (self.k(1 << TAG_SHIFT), self.k(K_PAIR as i64));
                self.need(ULT, xs[0], raise, slow);
                let kind = self.kind(xs[0]);
                self.need(EQ, kind, pair, slow);
                Some(self.load(xs[0], if name == "%car" { PAIR_CAR } else { PAIR_CDR } as i64))
            }
            "%null?" => { let nil = self.w(W::NIL); Some(self.truth(EQ, xs[0], nil)) }
            "%eq?" => {
                // Two words that differ, one of them a constant, are not the same; one word that is no float is the same as itself.
                let (yes, not, end) = (self.block(), self.block(), self.block());
                self.test(EQ, xs[0], xs[1], yes, not);
                self.start(yes);
                let (raise, floats) = (self.k(1 << TAG_SHIFT), self.k(((TAG_MIN - mem::layout("FLOAT-TAG")) << TAG_SHIFT) as i64));
                let up = self.v(Op::Sub, xs[0], raise);
                self.need(UGE, up, floats, slow);
                let one = self.w(W::bool(true));
                self.jump(end, &[one]);
                self.start(not);
                let (by, tag, zero) = (self.k(TAG_SHIFT as i64), self.k(TAG_CONST as i64), self.w(W::ZERO));
                let [a, b] = [xs[0], xs[1]].map(|x| self.v(Op::Shr, x, by));
                let (other, last) = (self.block(), self.block());
                self.test(EQ, a, tag, other, last);
                self.start(last);
                self.test(EQ, b, tag, other, slow);
                self.start(other);
                self.jump(end, &[zero]);
                Some(self.join(end))
            }
            "%lt" | "%le" | "%eq" => { let [a, b] = ints(self); Some(self.truth(match name { "%lt" => 12, "%le" => 14, _ => EQ }, a, b)) }
            "%add" | "%sub" => {
                let ys = ints(self);
                let (by, int) = (self.k(64 - TAG_SHIFT as i64), self.k(INT));
                let [a, b] = ys.map(|y| self.v(Op::Sar, y, by));
                let r = self.v(if name == "%add" { Op::Add } else { Op::Sub }, a, b);
                let cut = self.v(Op::Shl, r, by);
                let cut = self.v(Op::Sar, cut, by);
                self.need(EQ, cut, r, slow);
                Some(self.v(Op::Or, r, int))
            }
            _ => None,
        }
    }
}

/// How the host enters code, and how code asks for the code of a function it calls first.
fn doors(mem: &Mem) -> [Func; 2] {
    let mut enter = Print::new(3, Conv::Host, 0, mem);
    let r = enter.enter(Op::CallInd, Conv::Tail, 0, &[1, 2]);
    enter.act(Op::Ret, r);
    let mut lazy = Print::new(2, Conv::Tail, 0, mem);
    let f = lazy.load(0, -1);
    let code = lazy.call(first as *const () as usize, &[f]);
    lazy.enter(Op::Tail, Conv::Tail, code, &[0, 1]);
    [enter.f, lazy.f]
}

pub fn run(form: W, mem: Mem, say: fn(W) -> String) -> Result<String, String> {
    let mut c = Comp { mem: &mem, codes: Vec::new(), scopes: vec![Scope { names: Vec::new(), caps: Vec::new(), slots: 0 }] };
    let N::Fn(k, _) = c.func(&[form_param(&mem)], form)? else { unreachable!("a program is a function") };
    let codes = c.codes;
    let mut arena = Arena::anywhere(1 << 26).map_err(|e| e.to_string())?;
    let [enter, lazy] = doors(&mem).map(|f| place(&mut arena, f, &mem));
    let (enter, lazy) = (enter?, lazy?);
    let p = Prog { entries: codes.iter().map(|_| Cell::new(lazy)).collect(), codes, arena: RefCell::new(arena), enter };
    let saved = (CTX.replace((&p, &mem)), super::native::bind(&mem, apply1 as *const () as usize));
    let main = closure(k, 0);
    let r = if main == FAULT { FAULT } else { apply1(main, W::NIL) };
    CTX.set(saved.0);
    super::native::bind(saved.1.0, saved.1.1);
    super::ALLOCATED.set(mem.st(S_ALLOCATED).payload());
    if r == FAULT { Err(ERR.with(|e| e.borrow_mut().take()).unwrap_or_default()) } else { Ok(say(r)) }
}

/// The name of the operand a program ignores: no text can speak of it.
fn form_param(m: &Mem) -> W { m.static_str(b" ") }
