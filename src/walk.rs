use std::cell::{Cell, RefCell};

use crate::mem::{self, CLO_CAPS, CLO_CODE, Fault, K_CLO, K_PAIR, K_STR, Mem, PAIR_CAR, PAIR_CDR, S_IN_REFILL, S_REFILL, S_GLOBALS_HI, TAG_CONST, TAG_SHIFT, W};
use crate::ops::{OPS, fault_text};
use crate::kernel::{items_to, name, show};

enum N { K(W), L(usize), C(usize), Fail(W), Fn(usize, Box<[N]>), If(Box<[N; 3]>), App(Box<[N]>), Op(usize, Quick, Box<[N]>),
    Bind(usize, Box<[N; 2]>), Let(usize, Box<[N]>, Box<[(usize, usize, usize)]>, Box<N>) }

/// The ops a walk does at once when their operands are what is usual.
#[derive(Clone, Copy)]
enum Quick { Car, Cdr, Null, Same, Lt, Le, Eq, Add, Sub, No }

struct Code { params: usize, slots: usize, body: N }
struct Scope { names: Vec<(W, Option<usize>)>, caps: Vec<(W, Option<usize>)>, slots: usize }

struct Comp<'m> { mem: &'m Mem, codes: Vec<Code>, scopes: Vec<Scope>, fn_names: Vec<String> }

/// It reads QC forms straight from words: a name is one word per text, so a variable is found by its word.
impl Comp<'_> {
    fn var(&mut self, d: usize, x: W) -> Option<(N, Option<usize>)> {
        let s = &self.scopes[d];
        if let Some(i) = s.names.iter().rposition(|n| n.0 == x) { return Some((N::L(i), s.names[i].1)) }
        if let Some(i) = s.caps.iter().position(|n| n.0 == x) { return Some((N::C(i), s.caps[i].1)) }
        let (_, arity) = self.var(d.checked_sub(1)?, x)?;
        let s = &mut self.scopes[d];
        s.caps.push((x, arity));
        Some((N::C(s.caps.len() - 1), arity))
    }

    fn fn_arity(&self, e: W) -> Option<usize> {
        let (t, W::NIL) = items_to(e) else { return None };
        (t.len() == 3 && name(t[0]) == Some("fn")).then(|| items_to(t[1])).and_then(|(ps, tl)| (tl == W::NIL).then_some(ps.len()))
    }

    fn func(&mut self, ps: &[W], body: W) -> Result<N, String> {
        self.scopes.push(Scope { names: ps.iter().map(|&p| (p, None)).collect(), caps: Vec::new(), slots: ps.len() });
        let body = self.term(body)?;
        let s = self.scopes.pop().expect("a scope per function");
        self.codes.push(Code { params: ps.len(), slots: s.slots, body });
        let caps = s.caps.iter().map(|&(x, _)| self.var(self.scopes.len() - 1, x).expect("a capture is bound outside").0).collect();
        Ok(N::Fn(self.codes.len() - 1, caps))
    }

    fn terms(&mut self, ts: &[W]) -> Result<Box<[N]>, String> { ts.iter().map(|&t| self.term(t)).collect() }

    fn form(&self, xs: &[W]) -> W { xs.iter().rev().fold(W::NIL, |d, &a| self.mem.static_pair(a, d)) }
    fn sym(&self, s: &str) -> W { self.mem.static_str(s.as_bytes()) }
    fn fun(&self, x: &str, body: W) -> W { self.form(&[self.sym("fn"), self.form(&[self.sym(x)]), body]) }

    fn term(&mut self, v: W) -> Result<N, String> {
        if self.mem.is(v, K_STR) { return Ok(self.var(self.scopes.len() - 1, v).map_or(N::Fail(v), |(n, _)| n)) }
        if !self.mem.is(v, K_PAIR) { return Ok(N::K(v)) }
        let (form, tail) = items_to(v);
        if tail != W::NIL { return Err("a form is a proper list".into()) }
        match (name(form[0]), &form[1..]) {
            (Some("fn"), &[ps, body]) => { let ps = names(ps, "the parameters are not a list")?; self.func(&ps, body) }
            (Some("let"), &[binds, body]) => self.bind(binds, body),
            (Some("if"), &[c, a, b]) => Ok(N::If(Box::new([self.term(c)?, self.term(a)?, self.term(b)?]))),
            (Some("quote"), &[d]) => Ok(N::K(d)),
            (Some("reset"), &[body]) => { let t = self.form(&[self.fun("%u", body), W::NIL]); self.term(t) }
            (Some(form @ ("fn" | "let" | "if" | "quote" | "reset")), _) => Err(format!("malformed {form}")),
            (Some(op), args) if op.starts_with('%') => {
                let (Some(i), arity) = (crate::ops::find(op), crate::ops::arity(op).ok_or_else(|| format!("unknown op {op}"))?) else { return Ok(N::Fail(form[0])) };
                if arity != args.len() { return Err(format!("{op} takes {arity} operands, got {}", args.len())) }
                let quick = match op { "%car" => Quick::Car, "%cdr" => Quick::Cdr, "%null?" => Quick::Null, "%eq?" => Quick::Same, "%lt" => Quick::Lt, "%le" => Quick::Le, "%eq" => Quick::Eq,
                    "%add" => Quick::Add, "%sub" => Quick::Sub, _ => Quick::No };
                Ok(N::Op(i, quick, self.terms(args)?))
            }
            (Some("shift"), _) => Ok(N::Fail(form[0])),
            _ => {
                let compiled = self.terms(&form)?;
                if let Some((_, Some(want))) = self.mem.is(form[0], K_STR).then(|| self.var(self.scopes.len() - 1, form[0])).flatten()
                    && want != form.len() - 1 { return Err(format!("{}{} takes {want} arguments, got {}", self.fn_names.iter().rev().find(|n| !n.is_empty()).map_or_else(String::new, |n| format!("in {n}: ")), show(form[0]), form.len() - 1)) }
                Ok(N::App(compiled))
            }
        }
    }

    fn bind(&mut self, binds: W, body: W) -> Result<N, String> {
        let (pairs, tail) = items_to(binds);
        if tail != W::NIL { return Err("malformed let".into()) }
        let (xs, es): (Vec<W>, Vec<W>) = pairs.iter().map(|&p| match items_to(p) {
            (b, W::NIL) if b.len() == 2 && self.mem.is(b[0], K_STR) => Ok((b[0], b[1])),
            _ => Err(format!("malformed let binding {}", show(p))),
        }).collect::<Result<Vec<_>, String>>()?.into_iter().unzip();
        let arities: Vec<_> = es.iter().map(|&e| self.fn_arity(e)).collect();
        let (first, end) = (self.scopes.last().map_or(0, |s| s.names.len()), self.scopes.last().map_or(0, |s| s.names.len()) + xs.len());
        let s = self.scopes.last_mut().expect("a scope");
        s.names.extend(xs.iter().copied().zip(arities.iter().copied()));
        s.slots = s.slots.max(s.names.len());
        let inits: Box<[N]> = xs.iter().zip(&es).zip(&arities).map(|((&x, &e), &a)| { if a.is_some() { self.fn_names.push(show(x)) } let r = self.term(e); if a.is_some() { self.fn_names.pop(); } r }).collect::<Result<Vec<_>, _>>()?.into();
        let patches: Box<[_]> = inits.iter().enumerate().flat_map(|(i, e)| match e { N::Fn(_, caps) => caps.iter().enumerate().filter_map(move |(j, c)| match c { N::L(s) if (first..end).contains(s) => Some((i, j, *s)), _ => None }).collect(), _ => vec![] }).collect();
        let body = self.term(body)?;
        self.scopes.last_mut().expect("a scope").names.truncate(first);
        // A single nonrecursive binding has neither ordering nor backpatching work.
        if inits.len() == 1 && patches.is_empty() {
            return Ok(N::Bind(first, Box::new([inits.into_vec().pop().unwrap(), body])))
        }
        Ok(N::Let(first, inits, patches, Box::new(body)))
    }
}

fn names(ps: W, what: &str) -> Result<Vec<W>, String> {
    match items_to(ps) { (xs, W::NIL) if xs.iter().all(|&x| name(x).is_some()) => Ok(xs), (_, W::NIL) => Err("parameter is not a symbol".into()), _ => Err(what.into()) }
}

/// What a call gives that failed, ERR says why, and what gives way to the call in tail position it has set up.
const FAULT: W = W((TAG_CONST << TAG_SHIFT) | 0xffff);
const TAIL: W = W((TAG_CONST << TAG_SHIFT) | 0xfffe);

struct Walk<'m> { codes: Vec<Code>, mem: &'m Mem, err: RefCell<Option<String>>, passed: Cell<usize> }

/// A frame lies on the roots: the function in the word before it, its operands, the names it binds, and what waits for the rest of a form.
type Frame = *mut W;
fn at(f: Frame, i: usize) -> W { unsafe { *f.add(i) } }
fn put(f: Frame, i: usize, w: W) { unsafe { *f.add(i) = w } }

impl Walk<'_> {
    fn fault(&self, e: String) -> W { *self.err.borrow_mut() = Some(e); FAULT }

    fn call(&self, fr: Frame, mut n: usize) -> W {
        loop {
            let f = unsafe { *fr.sub(1) };
            if !self.mem.is(f, K_CLO) { return self.misfit(f, n) }
            let c = &self.codes[mem::get(f, CLO_CODE).payload() as usize];
            if c.params != n { return self.misfit(f, n) }
            for i in n..c.slots { put(fr, i, W::NIL) }
            let r = self.eval(&c.body, fr, c.slots, true);
            if r != TAIL { return r }
            n = self.passed.get();
        }
    }
    fn misfit(&self, f: W, n: usize) -> W { self.fault(fault_text(mem::layout("F-FN") | (n as u64) << 4, f)) }

    /// Tells the collector that the roots end at TOP.
    fn root(&self, top: Frame) { self.mem.set_st(S_GLOBALS_HI, W::uint(top as u64)) }

    /// Applies F to X above the roots.
    fn apply(&self, f: W, x: W) -> W {
        let top = self.mem.st(S_GLOBALS_HI).payload() as Frame;
        put(top, 0, f);
        put(top, 1, x);
        let r = self.call(unsafe { top.add(1) }, 1);
        self.root(top);
        r
    }

    /// Does GO, and again after each collection it asks for.
    fn retry(&self, go: impl Fn() -> Result<W, Fault>) -> W {
        loop {
            match go() {
                Ok(w) => return w,
                Err(Fault::Error(e)) => return self.fault(e),
                Err(Fault::Refill(bytes)) => {
                    if self.apply(self.mem.st(S_REFILL), W::uint(bytes)) == FAULT { return FAULT }
                    if self.mem.st(S_IN_REFILL).payload() != 0 { return self.fault("the heap reserve is spent".into()) }
                }
            }
        }
    }

    // Evaluate operands in order. Each result is a root before the next
    // operand runs, since that operand may trigger a moving collection.
    #[inline(always)]
    fn operands(&self, args: &[N], fr: Frame, d: usize) -> W {
        let mut last = W::NIL;
        for (j, a) in args.iter().enumerate() {
            last = self.eval(a, fr, d + j, false);
            if last == FAULT { break }
            put(fr, d + j, last);
        }
        last
    }

    // Most operands are already values. Keep their reads in the caller.
    #[inline(always)]
    fn eval(&self, n: &N, fr: Frame, d: usize, tail: bool) -> W {
        match n {
            N::K(w) => *w,
            N::L(i) => at(fr, *i),
            N::C(i) => mem::get(unsafe { *fr.sub(1) }, CLO_CAPS + i),
            _ => self.form(n, fr, d, tail),
        }
    }

    /// The value of N in the frame FR, whose first D words are in use.
    fn form(&self, mut n: &N, fr: Frame, d: usize, tail: bool) -> W {
        loop {
            match n {
                N::K(_) | N::L(_) | N::C(_) => return self.eval(n, fr, d, tail),
                N::Fail(x) => return self.fault(format!("unbound {}", show(*x))),
                N::Fn(k, caps) => {
                    self.root(unsafe { fr.add(d) });
                    let c = self.retry(|| self.mem.alloc(K_CLO, 1 + caps.len()));
                    if c != FAULT { mem::set(c, CLO_CODE, W::uint(*k as u64)); for (j, r) in caps.iter().enumerate() { mem::set(c, CLO_CAPS + j, self.eval(r, fr, d, false)) } }
                    return c
                }
                N::If(b) => { let c = self.eval(&b[0], fr, d, false); if c == FAULT { return c } n = if c.truthy() { &b[1] } else { &b[2] } }
                N::Bind(i, b) => {
                    let v = self.eval(&b[0], fr, d, false);
                    if v == FAULT { return v }
                    put(fr, *i, v);
                    n = &b[1]
                }
                N::Let(first, inits, patches, body) => {
                    for fns in [true, false] {
                        for (i, e) in inits.iter().enumerate().filter(|(_, e)| matches!(e, N::Fn(..)) == fns) {
                            let v = self.eval(e, fr, d, false);
                            if v == FAULT { return v }
                            put(fr, first + i, v);
                            if !fns { self.patch(fr, *first, patches.iter().filter(|p| p.2 == first + i)) }
                        }
                        if fns { self.patch(fr, *first, patches.iter()) }
                    }
                    n = body
                }
                N::Op(i, quick, args) => {
                    let last = self.operands(args, fr, d);
                    if last == FAULT { return FAULT }
                    if let Some(v) = self.quick(*quick, at(fr, d), last) { return v }
                    self.root(unsafe { fr.add(d + args.len()) });
                    return self.retry(|| OPS[*i].1(self.mem, unsafe { std::slice::from_raw_parts(fr.add(d), args.len()) }))
                }
                N::App(ts) => {
                    if self.operands(ts, fr, d) == FAULT { return FAULT }
                    if !tail { return self.call(unsafe { fr.add(d + 1) }, ts.len() - 1) }
                    unsafe { std::ptr::copy(fr.add(d), fr.sub(1), ts.len()) };
                    self.passed.set(ts.len() - 1);
                    return TAIL
                }
            }
        }
    }

    /// Puts names bound with functions into those functions, once each has its value.
    fn patch<'a>(&self, fr: Frame, first: usize, ps: impl Iterator<Item = &'a (usize, usize, usize)>) {
        for &(c, j, s) in ps { self.mem.put(at(fr, first + c), CLO_CAPS + j, at(fr, s)) }
    }

    #[inline(always)]
    fn quick(&self, q: Quick, a: W, b: W) -> Option<W> {
        let ints = || (a.is_small() && b.is_small()).then(|| (a.small_of(), b.small_of()));
        match q {
            Quick::Car => self.mem.is(a, K_PAIR).then(|| mem::get(a, PAIR_CAR)),
            Quick::Cdr => self.mem.is(a, K_PAIR).then(|| mem::get(a, PAIR_CDR)),
            Quick::Null => Some(W::bool(a == W::NIL)),
            Quick::Same => Some(W::bool(crate::ops::same(self.mem, a, b))),
            Quick::Lt => ints().map(|(a, b)| W::bool(a < b)),
            Quick::Le => ints().map(|(a, b)| W::bool(a <= b)),
            Quick::Eq => ints().map(|(a, b)| W::bool(a == b)),
            Quick::Add => ints().and_then(|(a, b)| W::small(a + b)),
            Quick::Sub => ints().and_then(|(a, b)| W::small(a - b)),
            Quick::No => None,
        }
    }
}

pub fn run(form: W, mem: Mem, say: fn(W) -> String) -> Result<String, String> {
    let mut c = Comp { mem: &mem, codes: Vec::new(), scopes: vec![Scope { names: Vec::new(), caps: Vec::new(), slots: 0 }], fn_names: Vec::new() };
    // The name of the operand a program ignores: no text can speak of it.
    let N::Fn(k, _) = c.func(&[mem.static_str(b" ")], form)? else { unreachable!("a program is a function") };
    let w = Walk { codes: c.codes, mem: &mem, err: RefCell::new(None), passed: Cell::new(0) };
    let main = w.retry(|| mem.alloc(K_CLO, 1).inspect(|&c| mem::set(c, CLO_CODE, W::uint(k as u64))));
    match if main == FAULT { main } else { w.apply(main, W::NIL) } { FAULT => Err(w.err.take().unwrap_or_default()), r => Ok(say(r)) }
}
