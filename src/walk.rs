use std::cell::{Cell, RefCell};

use crate::mem::{self, CLO_CAPS, CLO_CODE, Fault, K_CLO, K_PAIR, K_STR, Mem, PAIR_CAR, PAIR_CDR, S_IN_REFILL, S_REFILL, S_GLOBALS_HI, S_GLOBALS_LO, TAG_CONST, TAG_SHIFT, W};
use crate::ops::{OPS, fault_text};
use crate::kernel::{items_to, name, show};

enum N { K(W), L(usize), C(usize), Fail(W), Fn(usize, Box<[N]>), If(Box<[N; 3]>), App(Box<[N]>), Op(usize, Quick, Box<[N]>),
    Let(usize, Box<[N]>, Box<[(usize, usize, usize)]>, Box<N>), Reset(Box<N>), Shift(Box<N>, bool), Resume(Box<[N; 2]>) }

/// The ops a walk does at once when their operands are what is usual.
#[derive(Clone, Copy)]
enum Quick { Car, Cdr, Null, Same, Lt, Le, Eq, Add, Sub, No }

struct Code { params: usize, slots: usize, body: N }
struct Scope { names: Vec<W>, caps: Vec<W>, slots: usize }

struct Comp<'m> { mem: &'m Mem, codes: Vec<Code>, scopes: Vec<Scope> }

/// It reads QC forms straight from words: a name is one word per text, so a variable is found by its word.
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
            (Some("reset"), &[body]) => { let f = self.fun("%u", body); Ok(N::Reset(Box::new(self.term(f)?))) }
            (Some("shift"), &[k, body]) if self.mem.is(k, K_STR) => {
                let resume = self.fun("%v", self.form(&[self.sym("%resume"), self.sym("%kont"), self.sym("%v")]));
                let f = self.fun("%kont", self.form(&[self.sym("let"), self.form(&[self.form(&[k, resume])]), body]));
                Ok(N::Shift(Box::new(self.term(f)?), uses(k, body)))
            }
            (Some("%resume"), &[k, v]) => Ok(N::Resume(Box::new([self.term(k)?, self.term(v)?]))),
            (Some(form @ ("fn" | "let" | "if" | "quote" | "reset" | "shift")), _) => Err(format!("malformed {form}")),
            (Some(op), args) if op.starts_with('%') => {
                let (Some(i), arity) = (crate::ops::find(op), crate::ops::arity(op).ok_or_else(|| format!("unknown op {op}"))?) else { return Ok(N::Fail(form[0])) };
                if arity != args.len() && !(arity + 1 == args.len() && matches!(op, "%load" | "%slot" | "%store" | "%slot!")) { return Err(format!("{op} takes {arity} operands, got {}", args.len())) }
                let quick = match op { "%car" => Quick::Car, "%cdr" => Quick::Cdr, "%null?" => Quick::Null, "%eq?" => Quick::Same, "%lt" => Quick::Lt, "%le" => Quick::Le, "%eq" => Quick::Eq,
                    "%add" => Quick::Add, "%sub" => Quick::Sub, _ => Quick::No };
                Ok(N::Op(i, quick, self.terms(&args[..arity])?))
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

fn uses(k: W, v: W) -> bool { v == k || crate::kernel::pair(v) && (uses(k, mem::get(v, PAIR_CAR)) || uses(k, mem::get(v, PAIR_CDR))) }

/// What a call gives that failed, ERR says why, and what gives way to the call in tail position it has set up.
const FAULT: W = W((TAG_CONST << TAG_SHIFT) | 0xffff);
const TAIL: W = W((TAG_CONST << TAG_SHIFT) | 0xfffe);

struct Walk<'m> { codes: Vec<Code>, mem: &'m Mem, err: RefCell<Option<String>>, passed: Cell<usize>, left: Cell<Option<W>>, now: Cell<&'static Part>, parts: RefCell<Vec<&'static Part>> }

/// The body of a reset is walked on a stack and on roots of its own, so a shift can leave it standing; only one part walks at a time.
/// The first two words of its roots name the roots of the next part, for the collector.
struct Part { lo: Frame, hi: Cell<Frame>, walk: *const (), body: W, stack: usize, sp: Cell<usize>, back: Cell<usize>, said: Cell<Said>, given: Cell<W> }
#[derive(Clone, Copy)]
enum Said { Done(W), Shift(W), Left(W) }

impl Part {
    fn new(lo: Frame, walk: *const (), body: W, stack: usize, sp: usize) -> &'static Part {
        Box::leak(Box::new(Part { lo, hi: Cell::new(unsafe { lo.add(3) }), walk, body, stack, sp: Cell::new(sp), back: Cell::new(0), said: Cell::new(Said::Done(FAULT)), given: Cell::new(FAULT) }))
    }
    /// Goes back to the part that waits for this one.
    fn say(&self, s: Said) { self.said.set(s); unsafe { cross(self.sp.as_ptr(), self.back.get(), 0) } }
}

unsafe extern "C" {
    /// Keeps the registers a call must keep on this stack, its place in FROM, and goes on with the stack TO; a new one starts with P.
    fn cross(from: *mut usize, to: usize, p: usize);
}
#[cfg(target_arch = "x86_64")]
std::arch::global_asm!(".globl {0}", "{0}:", "push rbp", "push rbx", "push r12", "push r13", "push r14", "push r15", "mov [rdi], rsp", "mov rsp, rsi", "mov rdi, rdx",
    "pop r15", "pop r14", "pop r13", "pop r12", "pop rbx", "pop rbp", "ret", sym cross);
#[cfg(target_arch = "aarch64")]
std::arch::global_asm!(".globl {0}", "{0}:", "sub sp, sp, #160", "stp x19, x20, [sp]", "stp x21, x22, [sp, #16]", "stp x23, x24, [sp, #32]", "stp x25, x26, [sp, #48]", "stp x27, x28, [sp, #64]",
    "stp x29, x30, [sp, #80]", "stp d8, d9, [sp, #96]", "stp d10, d11, [sp, #112]", "stp d12, d13, [sp, #128]", "stp d14, d15, [sp, #144]", "mov x9, sp", "str x9, [x0]", "mov sp, x1", "mov x0, x2",
    "ldp x19, x20, [sp]", "ldp x21, x22, [sp, #16]", "ldp x23, x24, [sp, #32]", "ldp x25, x26, [sp, #48]", "ldp x27, x28, [sp, #64]", "ldp x29, x30, [sp, #80]", "ldp d8, d9, [sp, #96]",
    "ldp d10, d11, [sp, #112]", "ldp d12, d13, [sp, #128]", "ldp d14, d15, [sp, #144]", "add sp, sp, #160", "ret", sym cross);
/// Where a new stack finds the address it starts at: the place of the return address, or of x30, behind the kept registers.
const KEPT: (usize, usize) = if cfg!(target_arch = "x86_64") { (6, 8) } else { (11, 20) };

extern "C" fn begin(p: &'static Part) -> ! {
    let w = unsafe { &*(p.walk as *const Walk) };
    let r = w.apply(p.body, W::NIL);
    p.say(w.left.take().map_or(Said::Done(r), Said::Left));
    unreachable!("a part that is done")
}

/// How many bytes of roots a part may use: only those it touches become memory.
const ROOTS: u64 = 1 << 26;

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

    /// From here on P walks: the roots of all others stand behind its own.
    fn turn(&self, p: &'static Part) {
        self.now.replace(p).hi.set(self.mem.st(S_GLOBALS_HI).payload() as Frame);
        let mut last = p;
        for q in self.parts.borrow().iter().filter(|q| !std::ptr::eq(**q, p)) { put(last.lo, 0, W(q.lo as u64)); put(last.lo, 1, W(q.hi.get() as u64)); last = q }
        put(last.lo, 0, W(0));
        self.mem.set_st(S_GLOBALS_LO, W::uint(p.lo as u64));
        self.root(p.hi.get());
    }

    fn reset(&self, f: W) -> W {
        let (lo, stack) = (mem::map_at(0, ROOTS) as Frame, mem::map_at(0, crate::BIG_STACK as u64) as usize);
        let sp = stack + crate::BIG_STACK - 16 - KEPT.1 * 8;
        unsafe { *(sp as *mut usize).add(KEPT.0) = begin as *const () as usize }
        put(lo, 2, W::NIL);
        let p = Part::new(lo, std::ptr::from_ref(self).cast(), f, stack, sp);
        self.parts.borrow_mut().push(p);
        self.go(p)
    }

    /// Walks in the part P until it is done or gives way, and goes on here.
    fn go(&self, p: &'static Part) -> W {
        let back = self.now.get();
        self.turn(p);
        unsafe { cross(p.back.as_ptr(), p.sp.get(), std::ptr::from_ref(p) as usize) }
        self.turn(back);
        let gone = || { self.parts.borrow_mut().retain(|q| !std::ptr::eq(*q, p)); unsafe { libc::munmap(p.lo.cast(), ROOTS as usize); libc::munmap(p.stack as *mut _, crate::BIG_STACK); } };
        match p.said.get() {
            Said::Done(r) => { gone(); r }
            Said::Left(f) => { gone(); self.apply(f, W::NIL) }
            Said::Shift(f) => self.apply(f, W::uint(std::ptr::from_ref(p) as u64)),
        }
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

    /// The value of N in the frame FR, whose first D words are in use.
    fn eval(&self, mut n: &N, fr: Frame, d: usize, tail: bool) -> W {
        loop {
            match n {
                N::K(w) => return *w,
                N::L(i) => return at(fr, *i),
                N::C(i) => return mem::get(unsafe { *fr.sub(1) }, CLO_CAPS + i),
                N::Reset(f) => { let f = self.eval(f, fr, d, false); self.root(unsafe { fr.add(d) }); return if f == FAULT { f } else { self.reset(f) } }
                N::Shift(f, back) => {
                    let f = self.eval(f, fr, d, false);
                    if f == FAULT { return f }
                    if !back { self.left.set(Some(f)); return FAULT }
                    self.root(unsafe { fr.add(d) });
                    let p = self.now.get();
                    p.say(Said::Shift(f));
                    return p.given.get()
                }
                N::Resume(kv) => { let (k, v) = (self.eval(&kv[0], fr, d, false), self.eval(&kv[1], fr, d, false)); self.root(unsafe { fr.add(d) }); let p = unsafe { &*(k.payload() as *const Part) }; p.given.set(v); return self.go(p) }
                N::Fail(x) => return self.fault(format!("unbound {}", show(*x))),
                N::Fn(k, caps) => {
                    self.root(unsafe { fr.add(d) });
                    let c = self.retry(|| self.mem.alloc(K_CLO, 1 + caps.len()));
                    if c != FAULT { mem::set(c, CLO_CODE, W::uint(*k as u64)); for (j, r) in caps.iter().enumerate() { mem::set(c, CLO_CAPS + j, self.eval(r, fr, d, false)) } }
                    return c
                }
                N::If(b) => { let c = self.eval(&b[0], fr, d, false); if c == FAULT { return c } n = if c.truthy() { &b[1] } else { &b[2] } }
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
                    let mut last = W::NIL;
                    for (j, a) in args.iter().enumerate() { last = self.eval(a, fr, d + j, false); if last == FAULT { return last } put(fr, d + j, last) }
                    if let Some(v) = self.quick(*quick, at(fr, d), last) { return v }
                    self.root(unsafe { fr.add(d + args.len()) });
                    return self.retry(|| OPS[*i].1(self.mem, unsafe { std::slice::from_raw_parts(fr.add(d), args.len()) }))
                }
                N::App(ts) => {
                    for (j, t) in ts.iter().enumerate() { let v = self.eval(t, fr, d + j, false); if v == FAULT { return v } put(fr, d + j, v) }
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
            Quick::Same => (a.is_small() && b.is_small()).then(|| W::bool(a == b)),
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
    let mut c = Comp { mem: &mem, codes: Vec::new(), scopes: vec![Scope { names: Vec::new(), caps: Vec::new(), slots: 0 }] };
    // The name of the operand a program ignores: no text can speak of it.
    let N::Fn(k, _) = c.func(&[mem.static_str(b" ")], form)? else { unreachable!("a program is a function") };
    let first = Part::new(mem.st(S_GLOBALS_LO).payload() as Frame, std::ptr::null(), W::NIL, 0, 0);
    let w = Walk { codes: c.codes, mem: &mem, err: RefCell::new(None), passed: Cell::new(0), left: Cell::new(None), now: Cell::new(first), parts: RefCell::new(vec![first]) };
    let main = w.retry(|| mem.alloc(K_CLO, 1).inspect(|&c| mem::set(c, CLO_CODE, W::uint(k as u64))));
    match if main == FAULT { main } else { w.apply(main, W::NIL) } { FAULT => Err(w.err.take().unwrap_or_default()), r => Ok(say(r)) }
}
