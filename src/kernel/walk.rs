use std::cell::{Cell, RefCell};
use std::fmt::Write;

use super::mem::{self, CLO_CAPS, CLO_CODE, Fault, K_CLO, K_PAIR, K_STR, Mem, PAIR_CAR, PAIR_CDR, S_ALLOCATED, S_IN_REFILL, S_REFILL, S_REGS_TOP, TAG_CONST, TAG_MIN, TAG_SHIFT, W};
use crate::qs::code::Arena;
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
    let at = Print::func(&p.codes[k], m).and_then(|text| place(&mut p.arena.borrow_mut(), &text, m)).unwrap_or_else(|e| panic!("walk: {e}"));
    p.entries[k].set(at);
    at
}

fn place(arena: &mut Arena, text: &str, m: &Mem) -> Result<usize, String> {
    let code = crate::qs::compile(&[(text, vec!["f".into()])], m.state_addr() as i64, false).pop().ok_or("no code")??;
    arena.put(&code.bytes).map_err(|e| e.to_string())
}

const HEAD: &str = "    sig0 = (i64, i64) -> i64 tail\n    sig1 = (i64) -> i64 system_v\n    sig2 = (i64, i64) -> i64 system_v\n    sig3 = (i64, i64, i64) -> i64 system_v\n\n";
const FLAGS: &str = "notrap aligned";

/// Prints a function of (FRAME, OPERANDS). Its frame is on the roots: its operands, the names it binds, and what waits for the rest of a form.
struct Print<'m> { out: String, vals: usize, blocks: usize, slots: usize, mem: &'m Mem, fails: usize, order: Vec<usize> }

impl Print<'_> {
    fn func(c: &Code, mem: &Mem) -> Result<String, String> {
        let mut p = Print { out: format!("\nfunction u0:0(i64, i64) -> i64 tail {{\n{HEAD}block0(v0: i64, v1: i64):\n"), vals: 2, blocks: 2, slots: c.slots, mem, fails: 1, order: vec![0] };
        let (n, ok, bad) = (p.k(c.params as i64), p.block(), p.block());
        let fits = p.v(&format!("icmp eq v1, v{n}"));
        p.s(&format!("brif v{fits}, block{ok}, block{bad}"));
        p.start(bad, " cold");
        let f = p.v(&format!("load.i64 {FLAGS} v0-8"));
        let r = p.call(2, misfit as *const () as usize, &format!("v{f}, v1"));
        p.s(&format!("return v{r}"));
        p.start(ok, "");
        for i in c.params..c.slots { let nil = p.w(W::NIL); p.put(i, nil) }
        if let Some(v) = p.eval(&c.body, 0, true) { p.s(&format!("return v{v}")) }
        p.start(1, " cold");
        let e = p.w(FAULT);
        p.s(&format!("return v{e}"));
        p.out.push_str("}\n");
        Ok(p.in_order())
    }
    /// The text with its blocks numbered as they follow each other.
    fn in_order(self) -> String {
        let mut place = vec![0; self.blocks];
        for (k, &b) in self.order.iter().enumerate() { place[b] = k }
        let mut parts = self.out.split("block");
        let mut out = parts.next().unwrap_or_default().to_string();
        for part in parts {
            let n = part.bytes().take_while(u8::is_ascii_digit).count();
            let _ = write!(out, "block{}{}", place[part[..n].parse::<usize>().expect("a block's number")], &part[n..]);
        }
        out
    }
    fn s(&mut self, line: &str) { let _ = writeln!(self.out, "    {line}"); }
    fn v(&mut self, line: &str) -> usize { let v = self.vals; self.vals += 1; let _ = writeln!(self.out, "    v{v} = {line}"); v }
    fn k(&mut self, k: i64) -> usize { self.v(&format!("iconst.i64 {k}")) }
    fn w(&mut self, w: W) -> usize { self.k(w.0 as i64) }
    fn block(&mut self) -> usize { self.blocks += 1; self.blocks - 1 }
    fn start(&mut self, b: usize, how: &str) { self.order.push(b); let _ = writeln!(self.out, "block{b}{how}:"); }
    /// Block B with one parameter.
    fn join(&mut self, b: usize) -> usize { self.order.push(b); let v = self.vals; self.vals += 1; let _ = writeln!(self.out, "block{b}(v{v}: i64):"); v }
    fn put(&mut self, slot: usize, v: usize) { self.s(&format!("store {FLAGS} v{v}, v0+{}", 8 * slot)) }
    fn test(&mut self, t: &str, yes: usize, no: usize) { let t = self.v(t); self.s(&format!("brif v{t}, block{yes}, block{no}")) }

    /// Tells the collector that the first N slots of the frame are in use.
    fn root(&mut self, n: usize) {
        let up = self.k(INT + 8 * n as i64);
        let (t, st) = (self.v(&format!("iadd v0, v{up}")), self.k(self.mem.state_addr() as i64));
        self.s(&format!("store {FLAGS} v{t}, v{st}+{}", 8 * S_REGS_TOP));
    }
    fn call(&mut self, sig: usize, f: usize, args: &str) -> usize { let f = self.k(f as i64); self.v(&format!("call_indirect sig{sig}, v{f}({args})")) }
    /// The value V of a call, unless it is a fault: the function ends with that.
    fn sound(&mut self, v: usize) -> usize {
        let (bad, on) = (self.w(FAULT), self.block());
        self.test(&format!("icmp eq v{v}, v{bad}"), self.fails, on);
        self.start(on, "");
        v
    }

    fn atom(n: &N) -> bool { matches!(n, N::K(_) | N::L(_) | N::C(_)) }
    fn slot(&mut self, n: &N) -> usize {
        match n {
            N::K(w) => self.w(*w),
            N::L(i) => self.v(&format!("load.i64 {FLAGS} v0+{}", 8 * i)),
            N::C(i) => { let f = self.v(&format!("load.i64 {FLAGS} v0-8")); self.v(&format!("load.i64 {FLAGS} v{f}+{}", 8 * (CLO_CAPS + i))) }
            _ => unreachable!("a capture is a slot"),
        }
    }
    /// Evaluates TS into the frame from D on, and gives their values as far as they are known after the last.
    fn lay(&mut self, ts: &[N], d: usize) {
        for (j, t) in ts.iter().enumerate() { let v = self.value(t, d + j); self.put(self.slots + d + j, v) }
    }
    fn value(&mut self, n: &N, d: usize) -> usize { self.eval(n, d, false).expect("a value") }

    /// The value of N with D slots of the frame waiting, or none when a call in tail position took the function's place.
    fn eval(&mut self, n: &N, d: usize, tail: bool) -> Option<usize> {
        match n {
            N::K(_) | N::L(_) | N::C(_) => Some(self.slot(n)),
            N::Fail(x) => { let x = self.w(*x); let r = self.call(1, unbound as *const () as usize, &format!("v{x}")); Some(self.sound(r)) }
            N::Fn(k, caps) => {
                self.root(self.slots + d);
                let (k, n) = (self.k(*k as i64), self.k(caps.len() as i64));
                let c = self.call(2, closure as *const () as usize, &format!("v{k}, v{n}"));
                self.sound(c);
                for (j, r) in caps.iter().enumerate() { let v = self.slot(r); self.s(&format!("store {FLAGS} v{v}, v{c}+{}", 8 * (CLO_CAPS + j))) }
                Some(c)
            }
            N::If(b) => {
                let (yes, no, join) = (self.block(), self.block(), self.block());
                self.branch(&b[0], d, yes, no);
                let mut joined = false;
                for (at, e) in [(yes, &b[1]), (no, &b[2])] { self.start(at, ""); if let Some(v) = self.eval(e, d, tail) { self.s(&format!("jump block{join}(v{v})")); joined = true } }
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
                let f = self.v(&format!("load.i64 {FLAGS} v0+{}", 8 * at));
                let (yes, no, on) = (self.block(), self.block(), self.block());
                let raise = self.k(1 << TAG_SHIFT);
                self.test(&format!("icmp ult v{f}, v{raise}"), yes, no);
                self.start(no, " cold");
                let count = self.k(n as i64);
                let r = self.call(2, misfit as *const () as usize, &format!("v{f}, v{count}"));
                self.s(&format!("return v{r}"));
                self.start(yes, "");
                let (kind, clo) = (self.v(&format!("uload8.i64 {FLAGS} v{f}")), self.k(K_CLO as i64));
                self.test(&format!("icmp eq v{kind}, v{clo}"), on, no);
                self.start(on, "");
                let (cell, int, count) = (self.v(&format!("load.i64 {FLAGS} v{f}+{}", 8 * CLO_CODE)), self.k(INT), self.k(n as i64));
                let cell = self.v(&format!("bxor v{cell}, v{int}"));
                let code = self.v(&format!("load.i64 {FLAGS} v{cell}"));
                if tail {
                    let vs: Vec<usize> = (0..=n).map(|j| self.v(&format!("load.i64 {FLAGS} v0+{}", 8 * (at + j)))).collect();
                    for (j, v) in vs.into_iter().enumerate() { self.s(&format!("store {FLAGS} v{v}, v0{:+}", 8 * (j as i64 - 1))) }
                    self.s(&format!("return_call_indirect sig0, v{code}(v0, v{count})"));
                    return None
                }
                let up = self.k(8 * (at as i64 + 1));
                let frame = self.v(&format!("iadd v0, v{up}"));
                let r = self.v(&format!("call_indirect sig0, v{code}(v{frame}, v{count})"));
                Some(self.sound(r))
            }
        }
    }

    /// Puts names bound with functions into those functions, once each has its value.
    fn patch<'a>(&mut self, first: usize, ps: impl Iterator<Item = &'a (usize, usize, usize)>) {
        for &(c, j, s) in ps { let (f, v) = (self.slot(&N::L(first + c)), self.slot(&N::L(s))); let j = self.k((CLO_CAPS + j) as i64); self.call(3, patched as *const () as usize, &format!("v{f}, v{j}, v{v}")); }
    }

    fn branch(&mut self, c: &N, d: usize, yes: usize, no: usize) {
        if let N::If(b) = c {
            let (a, o) = (self.block(), self.block());
            self.branch(&b[0], d, a, o);
            for (at, e) in [(a, &b[1]), (o, &b[2])] { self.start(at, ""); self.branch(e, d, yes, no) }
            return
        }
        if let N::K(w) = c { return self.s(&format!("jump block{}", if w.truthy() { yes } else { no })) }
        let v = self.value(c, d);
        for falsy in [W::ZERO, W::FALSE] { let (k, on) = (self.w(falsy), self.block()); self.test(&format!("icmp eq v{v}, v{k}"), no, on); self.start(on, "") }
        self.s(&format!("jump block{yes}"));
    }

    /// The operation I: what is usual in place, the rest in `op`.
    fn op(&mut self, i: usize, args: &[N], d: usize) -> usize {
        let (at, n) = (self.slots + d, args.len());
        let xs: Vec<usize> = if args.iter().all(Self::atom) { args.iter().map(|a| self.slot(a)).collect() } else {
            for (j, a) in args.iter().enumerate() {
                let v = self.value(a, d + j);
                if j + 1 == n {
                    let mut xs: Vec<usize> = (at..at + j).map(|k| self.v(&format!("load.i64 {FLAGS} v0+{}", 8 * k))).collect();
                    xs.push(v);
                    return self.op_of(i, xs, at)
                }
                self.put(at + j, v)
            }
            Vec::new()
        };
        self.op_of(i, xs, at)
    }
    fn op_of(&mut self, i: usize, xs: Vec<usize>, at: usize) -> usize {
        let (slow, join) = (self.block(), self.block());
        let quick = self.quick(OPS[i].0, &xs, slow);
        if let Some(v) = quick { self.s(&format!("jump block{join}(v{v})")) } else { self.s(&format!("jump block{slow}")) }
        self.start(slow, if quick.is_some() { " cold" } else { "" });
        for (j, &x) in xs.iter().enumerate() { self.put(at + j, x) }
        self.root(at + xs.len());
        let up = self.k(8 * at as i64);
        let (i, args, n) = (self.k(i as i64), self.v(&format!("iadd v0, v{up}")), self.k(xs.len() as i64));
        let r = self.call(3, op as *const () as usize, &format!("v{i}, v{args}, v{n}"));
        self.sound(r);
        self.s(&format!("jump block{join}(v{r})"));
        self.join(join)
    }
    fn truth(&mut self, t: &str) -> usize { let (t, int) = (self.v(t), self.k(INT)); let t = self.v(&format!("uextend.i64 v{t}")); self.v(&format!("bor v{t}, v{int}")) }
    fn need(&mut self, t: &str, slow: usize) { let on = self.block(); self.test(t, on, slow); self.start(on, "") }
    fn quick(&mut self, name: &str, xs: &[usize], slow: usize) -> Option<usize> {
        let ints = |p: &mut Self| {
            let (both, int, by) = (p.v(&format!("band v{}, v{}", xs[0], xs[1])), p.k(INT), p.k(64 - TAG_SHIFT as i64));
            p.need(&format!("icmp uge v{both}, v{int}"), slow);
            [xs[0], xs[1]].map(|x| p.v(&format!("ishl v{x}, v{by}")))
        };
        match name {
            "%car" | "%cdr" => {
                let (raise, pair) = (self.k(1 << TAG_SHIFT), self.k(K_PAIR as i64));
                self.need(&format!("icmp ult v{}, v{raise}", xs[0]), slow);
                let kind = self.v(&format!("uload8.i64 {FLAGS} v{}", xs[0]));
                self.need(&format!("icmp eq v{kind}, v{pair}"), slow);
                Some(self.v(&format!("load.i64 {FLAGS} v{}+{}", xs[0], 8 * if name == "%car" { PAIR_CAR } else { PAIR_CDR })))
            }
            "%null?" => { let nil = self.w(W::NIL); Some(self.truth(&format!("icmp eq v{}, v{nil}", xs[0]))) }
            "%eq?" => {
                // Two words that differ, one of them a constant, are not the same; one word that is no float is the same as itself.
                let (yes, not, end) = (self.block(), self.block(), self.block());
                self.test(&format!("icmp eq v{}, v{}", xs[0], xs[1]), yes, not);
                self.start(yes, "");
                let (raise, floats) = (self.k(1 << TAG_SHIFT), self.k(((TAG_MIN - mem::layout("FLOAT-TAG")) << TAG_SHIFT) as i64));
                let up = self.v(&format!("isub v{}, v{raise}", xs[0]));
                self.need(&format!("icmp uge v{up}, v{floats}"), slow);
                let one = self.w(W::bool(true));
                self.s(&format!("jump block{end}(v{one})"));
                self.start(not, "");
                let (by, tag, zero) = (self.k(TAG_SHIFT as i64), self.k(TAG_CONST as i64), self.w(W::ZERO));
                let [a, b] = [xs[0], xs[1]].map(|x| self.v(&format!("ushr v{x}, v{by}")));
                let other = self.block();
                self.test(&format!("icmp eq v{a}, v{tag}"), other, other + 1);
                self.block();
                self.start(other + 1, "");
                self.test(&format!("icmp eq v{b}, v{tag}"), other, slow);
                self.start(other, "");
                self.s(&format!("jump block{end}(v{zero})"));
                Some(self.join(end))
            }
            "%lt" | "%le" | "%eq" => { let [a, b] = ints(self); Some(self.truth(&format!("icmp {} v{a}, v{b}", match name { "%lt" => "slt", "%le" => "sle", _ => "eq" }))) }
            "%add" | "%sub" => {
                let ys = ints(self);
                let (by, int) = (self.k(64 - TAG_SHIFT as i64), self.k(INT));
                let [a, b] = ys.map(|y| self.v(&format!("sshr v{y}, v{by}")));
                let r = self.v(&format!("{} v{a}, v{b}", if name == "%add" { "iadd" } else { "isub" }));
                let cut = self.v(&format!("ishl v{r}, v{by}"));
                let cut = self.v(&format!("sshr v{cut}, v{by}"));
                self.need(&format!("icmp eq v{cut}, v{r}"), slow);
                Some(self.v(&format!("bor v{r}, v{int}")))
            }
            _ => None,
        }
    }
}

/// How the host enters code, and how code asks for the code of a function it calls first.
fn doors() -> [String; 2] {
    [format!("\nfunction u0:0(i64, i64, i64) -> i64 system_v {{\n{HEAD}block0(v0: i64, v1: i64, v2: i64):\n    v3 = call_indirect sig0, v0(v1, v2)\n    return v3\n}}\n"),
     format!("\nfunction u0:0(i64, i64) -> i64 tail {{\n{HEAD}block0(v0: i64, v1: i64):\n    v2 = load.i64 {FLAGS} v0-8\n    v3 = iconst.i64 {}\n    v4 = call_indirect sig1, v3(v2)\n    return_call_indirect sig0, v4(v0, v1)\n}}\n", first as *const () as usize)]
}

pub fn run(form: W, mem: Mem, say: fn(W) -> String) -> Result<String, String> {
    let mut c = Comp { mem: &mem, codes: Vec::new(), scopes: vec![Scope { names: Vec::new(), caps: Vec::new(), slots: 0 }] };
    let N::Fn(k, _) = c.func(&[form_param(&mem)], form)? else { unreachable!("a program is a function") };
    let codes = c.codes;
    let mut arena = Arena::anywhere(1 << 26).map_err(|e| e.to_string())?;
    let [enter, lazy] = doors().map(|t| place(&mut arena, &t, &mem));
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
