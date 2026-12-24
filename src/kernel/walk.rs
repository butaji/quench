use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use super::mem::{self, CLO_CAPS, CLO_CODE, Fault, K_CLO, K_PAIR, K_STR, Mem, S_ALLOCATED, S_IN_REFILL, S_REFILL, S_REGS_TOP, W};
use super::ops::OPS;
use super::{items_to, name, show};

/// Every place in a frame is known here: AT is the first one behind what is bound and what waits, where a call builds the next frame and
/// where the collector may stop. What waits is only what no slot, capture or constant holds.
enum N { K(W), L(usize), C(usize), Fail(W), Fn(usize, usize, Box<[N]>), If(Box<[N; 3]>), App(usize, Box<[N]>), Op(usize, usize, Box<[N]>),
    Let(usize, Box<[(usize, N, Patches)]>, Box<N>) }
/// (closure's slot, capture, slot): the captures that a binding fills in closures made before it.
type Patches = Box<[(usize, usize, usize)]>;
/// Why a program ends; one word, so that a result travels in two registers.
type Ends = Box<String>;

struct Code { params: usize, body: N }
struct Scope { live: usize, caps: Vec<W>, cap_at: HashMap<u64, usize, super::Quick> }

/// BOUND has the places of each name, (scope, slot), the innermost one last.
struct Comp<'m> { mem: &'m Mem, codes: Vec<Code>, scopes: Vec<Scope>, bound: HashMap<u64, Vec<(usize, usize)>, super::Quick>, forms: HashMap<u64, Form, super::Quick> }

#[derive(Clone, Copy)]
enum Form { Word(&'static str), Op(usize), Unknown, Call }

/// The walker reads QC forms straight from words: a name is one word per text, so a variable is found by its word.
impl Comp<'_> {
    fn var(&mut self, d: usize, x: W) -> Option<N> {
        let &(home, slot) = self.bound.get(&x.0)?.iter().rfind(|b| b.0 <= d)?;
        if home == d { return Some(N::L(slot)) }
        let first = (home + 1..=d).rev().find(|&k| self.scopes[k].cap_at.contains_key(&x.0)).map_or(home + 1, |k| k + 1);
        for s in &mut self.scopes[first..=d] { s.cap_at.insert(x.0, s.caps.len()); s.caps.push(x) }
        Some(N::C(self.scopes[d].cap_at[&x.0]))
    }

    fn enter(&mut self, xs: &[W]) -> usize {
        let d = self.scopes.len() - 1;
        let s = &mut self.scopes[d];
        let first = s.live;
        s.live += xs.len();
        for (i, x) in xs.iter().enumerate() { self.bound.entry(x.0).or_default().push((d, first + i)) }
        first
    }
    fn leave(&mut self, xs: &[W]) {
        self.scopes.last_mut().expect("a scope").live -= xs.len();
        for x in xs { self.bound.get_mut(&x.0).expect("a bound name").pop(); }
    }

    fn func(&mut self, ps: &[W], body: W) -> Result<N, String> {
        self.scopes.push(Scope { live: 0, caps: Vec::new(), cap_at: HashMap::default() });
        self.enter(ps);
        let body = self.term(body)?;
        self.leave(ps);
        let s = self.scopes.pop().expect("a scope per function");
        self.codes.push(Code { params: ps.len(), body });
        let k = self.codes.len() - 1;
        let caps = s.caps.iter().map(|&x| self.var(self.scopes.len() - 1, x).expect("a capture is bound outside")).collect();
        Ok(N::Fn(k, self.live(), caps))
    }

    /// What a form with the head X is: asked once for each name.
    fn head(&mut self, x: W) -> Form {
        if !self.mem.is(x, K_STR) { return Form::Call }
        *self.forms.entry(x.0).or_insert_with(|| match name(x) {
            Some(w @ ("fn" | "let" | "if" | "quote" | "reset" | "shift")) => Form::Word(w),
            Some(op) if op.starts_with('%') => super::ops::find(op).map_or(Form::Unknown, Form::Op),
            _ => Form::Call,
        })
    }

    fn live(&self) -> usize { self.scopes.last().map_or(0, |s| s.live) }

    /// The parts TS, each of which finds behind it the ones before it that WAIT, and the place where the first of them waits.
    fn terms(&mut self, ts: &[W], waits: fn(&N) -> bool) -> Result<(usize, Box<[N]>), String> {
        let at = self.live();
        let parts = ts.iter().map(|&t| { let n = self.term(t)?; self.scopes.last_mut().expect("a scope").live += usize::from(waits(&n)); Ok(n) }).collect::<Result<_, String>>()?;
        self.scopes.last_mut().expect("a scope").live = at;
        Ok((at, parts))
    }

    fn form(&self, xs: &[W]) -> W { xs.iter().rev().fold(W::NIL, |d, &a| self.mem.static_pair(a, d)) }
    fn sym(&self, s: &str) -> W { self.mem.static_str(s.as_bytes()) }
    fn fun(&self, x: &str, body: W) -> W { self.form(&[self.sym("fn"), self.form(&[self.sym(x)]), body]) }

    fn term(&mut self, v: W) -> Result<N, String> {
        if self.mem.is(v, K_STR) { return Ok(self.var(self.scopes.len() - 1, v).unwrap_or(N::Fail(v))) }
        if !self.mem.is(v, K_PAIR) { return Ok(N::K(v)) }
        let (form, tail) = items_to(v);
        if tail != W::NIL { return Err("a form is a proper list".into()) }
        let word = match self.head(form[0]) {
            Form::Word(w) => w,
            Form::Op(i) => {
                let (arity, args) = (super::ops::ARITY[i], &form[1..]);
                if arity != args.len() { return Err(format!("{} takes {arity} operands, got {}", show(form[0]), args.len())) }
                let (at, args) = self.terms(args, |n| !matches!(n, N::K(_) | N::L(_) | N::C(_)))?;
                return Ok(N::Op(i, at, args));
            }
            Form::Unknown => return Err(format!("unknown op {}", show(form[0]))),
            Form::Call => { let (at, ts) = self.terms(&form, |_| true)?; return Ok(N::App(at, ts)) }
        };
        match (word, &form[1..]) {
            ("fn", &[ps, body]) => { let ps = names(ps, "the parameters are not a list")?; self.func(&ps, body) }
            ("let", &[binds, body]) => self.bind(binds, body),
            ("if", &[c, a, b]) => Ok(N::If(Box::new([self.term(c)?, self.term(a)?, self.term(b)?]))),
            ("quote", &[d]) => Ok(N::K(d)),
            ("reset", &[body]) => { let t = self.form(&[self.sym("%seg-run"), self.fun("%u", body)]); self.term(t) }
            ("shift", &[k, body]) if self.mem.is(k, K_STR) && uses(k, body) => {
                let resume = self.fun("%v", self.form(&[self.sym("%seg-resume"), self.sym("%kont"), self.sym("%v")]));
                let t = self.form(&[self.sym("%seg-suspend"), self.fun("%kont", self.form(&[self.sym("let"), self.form(&[self.form(&[k, resume])]), body]))]);
                self.term(t)
            }
            ("shift", &[k, body]) if self.mem.is(k, K_STR) => { let t = self.form(&[self.sym("%seg-exit"), self.fun("%u", body)]); self.term(t) }
            (form, _) => Err(format!("malformed {form}")),
        }
    }

    fn bind(&mut self, binds: W, body: W) -> Result<N, String> {
        let (pairs, tail) = items_to(binds);
        if tail != W::NIL { return Err("malformed let".into()) }
        let (xs, es): (Vec<W>, Vec<W>) = pairs.iter().map(|&p| match items_to(p) {
            (b, W::NIL) if b.len() == 2 && self.mem.is(b[0], K_STR) => Ok((b[0], b[1])),
            _ => Err(format!("malformed let binding {}", show(p))),
        }).collect::<Result<Vec<_>, String>>()?.into_iter().unzip();
        // Functions are made first: each of them may name any binding, and gets what is bound later when it is there.
        let first = self.enter(&xs);
        let (_, inits) = self.terms(&es, |_| false)?;
        let (mut order, rest): (Vec<usize>, Vec<usize>) = (0..xs.len()).partition(|&i| matches!(inits[i], N::Fn(..)));
        // The step after which each slot is there: the functions all come with the last of them.
        let mut patches = vec![Vec::new(); xs.len()];
        let mut step = vec![order.len().saturating_sub(1); xs.len()];
        for (k, &i) in rest.iter().enumerate() { step[i] = order.len() + k }
        for &i in &order {
            let N::Fn(_, _, caps) = &inits[i] else { continue };
            for (j, c) in caps.iter().enumerate() { if let N::L(s) = c && (first..first + xs.len()).contains(s) { patches[step[s - first]].push((first + i, j, *s)) } }
        }
        order.extend(rest);
        let mut inits: Vec<Option<N>> = inits.into_vec().into_iter().map(Some).collect();
        let steps = order.iter().zip(patches).map(|(&i, p)| (first + i, inits[i].take().expect("each binding once"), p.into())).collect();
        let body = self.term(body)?;
        self.leave(&xs);
        Ok(N::Let(first, steps, Box::new(body)))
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

#[cold]
fn refill(p: &Prog, m: &Mem, bytes: u64) -> Result<(), Ends> {
    let at = top(m);
    push(m, m.st(S_REFILL));
    push(m, W::uint(bytes));
    call(p, m, unsafe { at.add(1) }, 1)?;
    set_top(m, at);
    if m.st(S_IN_REFILL).payload() != 0 { return Err(Box::new("the heap reserve is spent".into())) }
    Ok(())
}

fn alloc(p: &Prog, m: &Mem, size: usize) -> Result<W, Ends> {
    loop {
        match m.alloc(K_CLO, size) { Ok(w) => return Ok(w), Err(Fault::Error(e)) => return Err(Box::new(e)), Err(Fault::Refill(b)) => refill(p, m, b)? }
    }
}

/// The ops a program runs most are called by a constant index, so their one definition in OPS is inlined here.
#[inline(always)]
fn run_op(i: usize, m: &Mem, v: &[W]) -> Result<W, Fault> {
    macro_rules! direct { ($($name:literal)*) => { match i { $(x if x == const { super::ops::index($name) } => (const { OPS[super::ops::index($name)].1 })(m, v),)* _ => OPS[i].1(m, v) } } }
    direct!("%car" "%cdr" "%cons" "%eq?" "%null?" "%lt" "%add" "%sub" "%eq" "%load" "%store" "%kind" "%ptr?")
}

/// Runs operation I on the N operands that ARG reads. It reads them again after a refill, which moves them.
#[inline(always)]
fn op(p: &Prog, m: &Mem, i: usize, n: usize, arg: impl Fn(&mut [W])) -> Result<W, Ends> {
    loop {
        let mut v = [W::NIL; 3];
        arg(&mut v[..n]);
        let r = run_op(i, m, &v[..n]);
        if FAILED.get() { FAILED.set(false); return Err(Box::new(ERR.with(|e| e.borrow_mut().take()).unwrap_or_default())) }
        match r { Ok(w) => return Ok(w), Err(Fault::Error(e)) => return Err(Box::new(e)), Err(Fault::Refill(b)) => refill(p, m, b)? }
    }
}

#[inline(always)]
fn enter(p: &Prog, m: &Mem, fb: *mut W, n: usize) -> Result<&'static Code, Ends> {
    let f = unsafe { *fb.sub(1) };
    let code: Option<&'static Code> = m.is(f, K_CLO).then(|| unsafe { &*(&p.codes[mem::get(f, CLO_CODE).payload() as usize] as *const Code) });
    let Some(code) = code.filter(|c| c.params == n) else { return Err(Box::new(super::native::fault_text(mem::layout("F-FN") | (n as u64) << 4, f))) };
    Ok(code)
}

fn call(p: &Prog, m: &Mem, fb: *mut W, n: usize) -> Result<W, Ends> { eval(p, m, &enter(p, m, fb, n)?.body, fb, true) }

/// What needs no step: a constant, a slot of the frame FB or a capture of its function. The frame holds it, so nothing else has to.
#[inline(always)]
fn leaf(n: &N, fb: *mut W) -> Option<W> {
    match n { N::K(w) => Some(*w), N::L(i) => Some(unsafe { *fb.add(*i) }), N::C(i) => Some(mem::get(unsafe { *fb.sub(1) }, CLO_CAPS + i)), _ => None }
}

#[inline(always)]
fn value(p: &Prog, m: &Mem, n: &N, fb: *mut W) -> Result<W, Ends> { if let Some(w) = leaf(n, fb) { Ok(w) } else { eval(p, m, n, fb, false) } }

fn eval(p: &Prog, m: &Mem, mut n: &N, fb: *mut W, tail: bool) -> Result<W, Ends> {
    loop {
        match n {
            N::K(_) | N::L(_) | N::C(_) => return Ok(leaf(n, fb).expect("a leaf")),
            N::Fail(x) => return Err(Box::new(format!("unbound {}", show(*x)))),
            N::Fn(k, at, caps) => {
                set_top(m, unsafe { fb.add(*at) });
                let c = alloc(p, m, 1 + caps.len())?;
                mem::set(c, CLO_CODE, W::uint(*k as u64));
                for (j, r) in caps.iter().enumerate() { mem::set(c, CLO_CAPS + j, leaf(r, fb).expect("a capture is a slot")) }
                return Ok(c);
            }
            N::If(b) => n = if value(p, m, &b[0], fb)?.truthy() { &b[1] } else { &b[2] },
            N::Let(first, steps, body) => {
                for i in 0..steps.len() { unsafe { *fb.add(first + i) = W::NIL } }
                for (slot, e, patches) in steps {
                    let v = value(p, m, e, fb)?;
                    unsafe { *fb.add(*slot) = v }
                    for &(c, j, s) in patches { m.put(unsafe { *fb.add(c) }, CLO_CAPS + j, unsafe { *fb.add(s) }) }
                }
                n = body;
            }
            N::Op(i, at, args) => {
                let base = unsafe { fb.add(*at) };
                let mut top = base;
                for a in args { if leaf(a, fb).is_none() { let w = eval(p, m, a, fb, false)?; unsafe { *top = w; top = top.add(1) } } }
                set_top(m, top);
                return op(p, m, *i, args.len(), |v| {
                    let mut at = base;
                    for (v, a) in v.iter_mut().zip(args) { *v = leaf(a, fb).unwrap_or_else(|| unsafe { let w = *at; at = at.add(1); w }) }
                });
            }
            N::App(at, ts) => {
                let base = unsafe { fb.add(*at) };
                for (i, t) in ts.iter().enumerate() { let v = value(p, m, t, fb)?; unsafe { *base.add(i) = v } }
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
    r.unwrap_or_else(|e| { ERR.with(|s| *s.borrow_mut() = Some(*e)); FAILED.set(true); W::NIL }).0
}

pub fn run(form: W, mem: Mem, say: fn(W) -> String) -> Result<String, String> {
    let mut c = Comp { mem: &mem, codes: Vec::new(), scopes: vec![Scope { live: 0, caps: Vec::new(), cap_at: HashMap::default() }], bound: HashMap::default(), forms: HashMap::default() };
    let N::Fn(k, ..) = c.func(&[], form)? else { unreachable!("a program is a function") };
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
    r.map(say).map_err(|e| *e)
}
