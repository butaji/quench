//! The bytecode VM. Its registers and its frames are two stacks of words in regions `Mem` mapped, so the
//! QC collector scans them as roots like any other words. A frame is a suspended activation: its closure,
//! its resume pc, its register base, the register that receives the value the activation above it
//! returns, and whether it delimits a `reset`. Calls and returns never recurse on the Rust stack.
//! `shift` copies the frames above the nearest delimiter, with their registers, into a continuation
//! object; applying one reinstates a fresh copy, so continuations are multi-shot. Closures, pairs,
//! blocks and continuations are objects of the heap (layout.qc). An instruction that cannot allocate
//! calls the heap's refill (heap.qc) as a frame whose return retries it.

use super::bc::{Arg, Code, Insn};
use super::mem::{self, CLO_CAPS, CLO_CODE, FRAME_BASE_SHIFT, FRAME_RET_MASK, FRAME_RET_SHIFT, FRAME_WORDS, Fault, K_CLO, K_KONT, KONT_LIVE, KONT_NFRAMES, KONT_NREGS, KONT_REGS, Mem, S_ALLOCATED, S_FRAMES_TOP, S_OVERFLOW, S_REFILL, S_REGS_TOP, W};
use super::ops::{self, OPS};
use super::{Value, lift, show_w};

/// A frame, decoded; `delim` marks the delimiter of a `reset` or of a continuation application.
#[derive(Clone, Copy)]
struct Entry { clo: W, pc: usize, base: usize, ret: u16, delim: bool }

impl Entry {
    fn words(self) -> [W; FRAME_WORDS] {
        let packed = ((self.base as u64) << FRAME_BASE_SHIFT) | (u64::from(self.ret) << FRAME_RET_SHIFT) | u64::from(self.delim);
        [self.clo, W::uint(self.pc as u64), W::uint(packed)]
    }
    fn of(w: &[W]) -> Entry {
        let p = w[2].payload();
        Entry { clo: w[0], pc: w[1].payload() as usize, base: (p >> FRAME_BASE_SHIFT) as usize, ret: ((p >> FRAME_RET_SHIFT) & FRAME_RET_MASK) as u16, delim: p & 1 == 1 }
    }
}

/// What an instruction does to the control; `Done` and `Error` leave the value in `Vm::out` or the
/// message in `Vm::err`, so a flow is one word and returns in a register.
enum Flow { Next, Done, Error }

struct Vm<'a> { codes: &'a [Code], code: &'a Code, mem: Mem, regs: *mut W, top: usize, frames: *mut W, nf: usize, cur: W, pc: usize, base: usize, out: W, err: String, overflowing: bool }

/// Runs the program `codes[top]` to its value.
pub fn run(codes: &[Code], top: u32, mem: Mem) -> Result<Value, String> {
    run_counting::<false>(codes, top, mem, &mut [], u64::MAX)
}

/// Runs the program `codes[top]` to its value and, when `COUNT`, adds to `counts[c]` the instructions
/// that code `c` ran and the times it was entered (its first instruction ran); a counted run stops
/// with an error once it has run `limit` instructions.
pub fn run_counting<const COUNT: bool>(codes: &[Code], top: u32, mem: Mem, counts: &mut [(u64, u64)], limit: u64) -> Result<Value, String> {
    let code = &codes[top as usize];
    let cur = match mem.alloc(K_CLO, 1) { Ok(c) => c, Err(_) => return Err("no heap for the program".into()) };
    mem::set(cur, CLO_CODE, W::uint(u64::from(top)));
    let (regs, frames) = (mem.regs(), mem.frames());
    let mut m = Vm { codes, code, mem, regs, top: 0, frames, nf: 0, cur, pc: 0, base: 0, out: W::NIL, err: String::new(), overflowing: false };
    for _ in 0..code.nregs { m.push(W::NIL) }
    let mut left = limit;
    loop {
        let code = m.code;
        if COUNT {
            if left == 0 { return Err(format!("instruction limit {limit} reached")) }
            left -= 1;
            // SAFETY: `code` is an element of `codes`.
            let c = &mut counts[unsafe { (code as *const Code).offset_from(codes.as_ptr()) } as usize];
            c.0 += 1;
            c.1 += u64::from(m.pc == 0);
        }
        let insn = &code.insns[m.pc];
        m.pc += 1;
        match m.exec(insn) {
            Flow::Next => {}
            Flow::Done => { super::ALLOCATED.set(m.mem.st(S_ALLOCATED).payload()); return Ok(lift(m.out)) }
            Flow::Error => { super::ALLOCATED.set(m.mem.st(S_ALLOCATED).payload()); return Err(m.err) }
        }
    }
}

impl<'a> Vm<'a> {
    #[inline(always)]
    fn exec(&mut self, insn: &Insn) -> Flow {
        match insn {
            Insn::Load { dst, src } => { let v = self.load(src); self.set(*dst, v) }
            Insn::Prim { op, dst, args } => { let v = self.prim(*op, args); return self.put(*dst, v) }
            Insn::Get { dst, p, i } => { let v = self.get(p, i); return self.put(*dst, v.map_err(Fault::from)) }
            Insn::Put { dst, p, i, v } => {
                let x = self.load(v);
                let r = self.put_cell(p, i, x).map(|()| x).map_err(Fault::from);
                return self.put(*dst, r);
            }
            Insn::IntRR { op, f, dst, a, b } => {
                let (x, y) = (self.reg(*a), self.reg(*b));
                if x.is_small() && y.is_small() && let Some(w) = W::small(f(x.small_of(), y.small_of())) { self.set(*dst, w); return Flow::Next }
                let v = self.prim(*op, &[Arg::Reg(*a), Arg::Reg(*b)]);
                return self.put(*dst, v);
            }
            Insn::IntRI { op, f, dst, a, imm } => {
                let x = self.reg(*a);
                if x.is_small() && let Some(w) = W::small(f(x.small_of(), *imm)) { self.set(*dst, w); return Flow::Next }
                let k = match W::small(*imm) { Some(k) => k, None => return self.fault("an int immediate past the payload".into()) };
                let v = OPS[*op as usize].2(&self.mem, &[x, k]);
                return self.put(*dst, v);
            }
            Insn::Br { op, f, a, b, to } => {
                let (x, y) = (self.load(a), self.load(b));
                let c = if x.is_small() && y.is_small() { Ok(f(x.small_of(), y.small_of()) != 0) } else { self.prim(*op, &[a.clone(), b.clone()]).map(W::truthy) };
                return match c { Ok(t) => { if !t { self.pc = *to } Flow::Next } Err(e) => self.stop(e) };
            }
            Insn::Flt2 { op, f, dst, a, b } => {
                let (x, y) = (self.load(a), self.load(b));
                let v = if x.is_float() && y.is_float() { Ok(f(x.as_float(), y.as_float())) } else { self.prim(*op, &[a.clone(), b.clone()]) };
                return self.put(*dst, v);
            }
            Insn::Make { dst, code, caps } => {
                let c = match self.mem.alloc(K_CLO, 1 + caps.len()) { Ok(c) => c, Err(e) => return self.stop(e) };
                mem::set(c, CLO_CODE, W::uint(u64::from(*code)));
                for (i, a) in caps.iter().enumerate() { mem::set(c, CLO_CAPS + i, self.load(a)) }
                self.set(*dst, c)
            }
            Insn::Patch { clo, slot, src } => {
                let (c, v) = (self.reg(*clo), self.reg(*src));
                if self.mem.is(c, K_CLO) { mem::set(c, CLO_CAPS + *slot as usize, v) }
            }
            Insn::Fail(n) => return self.fault(format!("unbound {n}")),
            Insn::Jump { to } => self.pc = *to,
            Insn::JumpIfFalse { c, to } => if !self.load(c).truthy() { self.pc = *to },
            Insn::Call { dst, f, args } => {
                let f = self.load(f);
                self.push_frame(Entry { clo: self.cur, pc: self.pc, base: self.base, ret: *dst, delim: false });
                let at = self.push_args(args);
                return self.apply(f, at);
            }
            Insn::TailCall { f, args } => {
                let f = self.load(f);
                let at = self.push_args(args);
                // The arguments move down over the frame they replace.
                let n = self.top - at;
                // SAFETY: both ranges are inside the register stack; `copy` allows the overlap.
                unsafe { std::ptr::copy(self.regs.add(at), self.regs.add(self.base), n) }
                self.top = self.base + n;
                return self.apply(f, self.base);
            }
            Insn::Ret(src) => {
                let v = self.load(src);
                self.top = self.base;
                let Some(e) = self.pop_frame() else {
                    self.out = v;
                    return Flow::Done;
                };
                (self.cur, self.pc, self.base) = (e.clo, e.pc, e.base);
                self.code = self.code_of(self.cur);
                self.set(e.ret, v)
            }
            Insn::Reset { dst, f } => {
                let f = self.load(f);
                self.push_frame(Entry { clo: self.cur, pc: self.pc, base: self.base, ret: *dst, delim: true });
                let at = self.top;
                return self.apply(f, at);
            }
            Insn::Shift { dst, f } => {
                let f = self.load(f);
                return self.shift(*dst, f);
            }
        }
        Flow::Next
    }

    fn fault(&mut self, e: String) -> Flow { self.err = e; Flow::Error }

    /// Stops the instruction: a refill call, after which it is retried, or a fault.
    fn stop(&mut self, f: Fault) -> Flow {
        match f {
            Fault::Error(e) => self.fault(e),
            Fault::Refill(bytes) => {
                self.pc -= 1;
                let refill = self.mem.st(S_REFILL);
                self.push_frame(Entry { clo: self.cur, pc: self.pc, base: self.base, ret: self.code.scratch(), delim: false });
                let at = self.top;
                self.push(W::uint(bytes));
                self.mem.set_st(S_REGS_TOP, W::uint(self.regs as u64 + (self.top * 8) as u64));
                self.mem.set_st(S_FRAMES_TOP, W::uint(self.frames as u64 + (self.nf * FRAME_WORDS * 8) as u64));
                self.apply(refill, at)
            }
        }
    }

    /// Stores `v` in `dst`, or stops.
    #[inline(always)]
    fn put(&mut self, dst: u16, v: Result<W, Fault>) -> Flow {
        match v {
            Ok(v) => { self.set(dst, v); Flow::Next }
            Err(e) => self.stop(e),
        }
    }

    /// The code of the closure `c`.
    fn code_of(&self, c: W) -> &'a Code {
        let codes = self.codes;
        &codes[mem::get(c, CLO_CODE).payload() as usize]
    }

    /// Applies `f` to the arguments in the registers from `at` on.
    #[inline(always)]
    fn apply(&mut self, f: W, at: usize) -> Flow {
        let n = self.top - at;
        if self.mem.is(f, K_CLO) {
            let code = self.code_of(f);
            if self.over(at + code.nregs, self.nf) { return self.overflow(at) }
            if code.params == n {
                for _ in n..code.nregs { self.push(W::NIL) }
                (self.base, self.pc, self.cur, self.code) = (at, 0, f, code);
                return Flow::Next;
            }
        } else if self.mem.is(f, K_KONT) && n == 1 {
            // The frame that calls the continuation is its delimiter.
            if self.nf > 0 { let mut e = self.frame(self.nf - 1); e.delim = true; self.set_frame(self.nf - 1, e) }
            self.top -= 1;
            let v = self.reg_abs(self.top);
            let r = self.top;
            let (nregs, nframes) = (mem::get(f, KONT_NREGS).payload() as usize, mem::get(f, KONT_NFRAMES).payload() as usize);
            if self.over(r + nregs, self.nf + nframes) { return self.fault("stack overflow".into()) }
            // SAFETY: the continuation's words and the stacks are disjoint mapped memory.
            unsafe { std::ptr::copy_nonoverlapping(mem::slot_ptr(f, KONT_REGS), self.regs.add(r), nregs) }
            self.top += nregs;
            let frames = KONT_REGS + nregs;
            for j in 0..nframes {
                let e = self.kont_frame(f, frames + j * FRAME_WORDS);
                self.push_frame(Entry { base: e.base + r, delim: false, ..e });
            }
            let live = self.kont_frame(f, KONT_LIVE);
            (self.cur, self.pc, self.base) = (live.clo, live.pc, live.base + r);
            self.code = self.code_of(live.clo);
            self.set(live.ret, v);
            return Flow::Next;
        }
        self.fault(format!("cannot apply {} to {n} operands", show_w(f)))
    }

    /// Whether stacks of `regs` registers and `frames` frames pass the limit: the soft one, or while the
    /// language's overflow closure runs, the slack past it. A call within the soft limit ends that state.
    #[inline(always)]
    fn over(&mut self, regs: usize, frames: usize) -> bool {
        let slack = if self.overflowing { mem::STACK_SLACK / 2 } else { 0 };
        let over = regs > mem::REGS_MAX + slack || frames > mem::FRAMES_MAX + slack;
        if !over && regs <= mem::REGS_MAX && frames <= mem::FRAMES_MAX { self.overflowing = false }
        over
    }

    /// A call at `at` past the stack limit: the language's overflow closure (S-OVERFLOW) runs in its
    /// place, with no operand, so the language raises its own error; without one, or past the slack, a fault.
    #[cold]
    fn overflow(&mut self, at: usize) -> Flow {
        let h = self.mem.st(S_OVERFLOW);
        if self.overflowing || !self.mem.is(h, K_CLO) { return self.fault("stack overflow".into()) }
        self.overflowing = true;
        self.top = at;
        self.apply(h, at)
    }

    fn kont_frame(&self, k: W, i: usize) -> Entry { Entry::of(&[mem::get(k, i), mem::get(k, i + 1), mem::get(k, i + 2)]) }

    /// Captures the frames above the nearest delimiter, and calls `f` on the continuation as the body
    /// of the reset: the delimiter stays, now the caller of `f`. The continuation is allocated first, so
    /// a refill retries the shift with nothing changed.
    fn shift(&mut self, dst: u16, f: W) -> Flow {
        let Some(i) = (0..self.nf).rev().find(|&i| self.frame(i).delim) else { return self.fault("shift outside reset".into()) };
        let d = self.frame(i);
        let cut = d.base + self.code_of(d.clo).nregs;
        let (nregs, nframes) = (self.top - cut, self.nf - i - 1);
        let k = match self.mem.alloc(K_KONT, KONT_REGS - 1 + nregs + nframes * FRAME_WORDS) { Ok(k) => k, Err(e) => return self.stop(e) };
        mem::set(k, KONT_NREGS, W::uint(nregs as u64));
        mem::set(k, KONT_NFRAMES, W::uint(nframes as u64));
        let live = Entry { clo: self.cur, pc: self.pc, base: self.base - cut, ret: dst, delim: false };
        for (j, w) in live.words().into_iter().enumerate() { mem::set(k, KONT_LIVE + j, w) }
        // SAFETY: the registers above the cut and the continuation's words are disjoint mapped memory.
        unsafe { std::ptr::copy_nonoverlapping(self.regs.add(cut), mem::slot_ptr(k, KONT_REGS), nregs) }
        for j in 0..nframes {
            let e = self.frame(i + 1 + j);
            for (x, w) in (Entry { base: e.base - cut, ..e }).words().into_iter().enumerate() { mem::set(k, KONT_REGS + nregs + j * FRAME_WORDS + x, w) }
        }
        self.set_frame(i, Entry { delim: false, ..d });
        self.nf = i + 1;
        self.top = cut;
        self.push(k);
        self.apply(f, cut)
    }

    /// Pushes the values of `args` as the next registers; returns where they start.
    #[inline(always)]
    fn push_args(&mut self, args: &[Arg]) -> usize {
        let at = self.top;
        for a in args {
            let v = self.load(a);
            self.push(v);
        }
        at
    }

    #[inline]
    fn get(&self, p: &Arg, i: &Arg) -> Result<W, String> {
        let p = self.load(p);
        Ok(mem::get(p, ops::cell(&self.mem, p, self.load(i))?))
    }

    #[inline]
    fn put_cell(&mut self, p: &Arg, i: &Arg, x: W) -> Result<(), String> {
        let p = self.load(p);
        mem::set(p, ops::cell(&self.mem, p, self.load(i))?, x);
        Ok(())
    }

    /// Runs op `op` on the operands.
    #[inline(always)]
    fn prim(&mut self, op: u16, args: &[Arg]) -> Result<W, Fault> {
        let f = OPS[op as usize].2;
        let mut v = [W::NIL; 3];
        if args.len() > 3 { return Err("an op takes at most three operands".into()) }
        for (slot, a) in v.iter_mut().zip(args) { *slot = self.load(a) }
        f(&self.mem, &v[..args.len()])
    }

    #[inline(always)]
    fn load(&self, a: &Arg) -> W {
        match a {
            Arg::Reg(r) => self.reg(*r),
            Arg::Const(k) => self.code.consts[*k as usize],
            Arg::Env(i) => mem::get(self.cur, CLO_CAPS + *i as usize),
        }
    }

    // SAFETY of the stack accessors below: the register and frame stacks are mapped regions of
    // REGS-RESERVE and FRAMES-RESERVE bytes; every index is below the stack's top.
    #[inline(always)] fn reg(&self, r: u16) -> W { self.reg_abs(self.base + r as usize) }
    #[inline(always)] fn reg_abs(&self, i: usize) -> W { unsafe { *self.regs.add(i) } }
    /// Stores `v` in register `r`.
    #[inline(always)] fn set(&mut self, r: u16, v: W) { unsafe { *self.regs.add(self.base + r as usize) = v } }
    #[inline(always)] fn push(&mut self, v: W) { unsafe { *self.regs.add(self.top) = v } self.top += 1 }
    fn frame(&self, i: usize) -> Entry { Entry::of(unsafe { std::slice::from_raw_parts(self.frames.add(i * FRAME_WORDS), FRAME_WORDS) }) }
    fn set_frame(&mut self, i: usize, e: Entry) {
        for (j, w) in e.words().into_iter().enumerate() { unsafe { *self.frames.add(i * FRAME_WORDS + j) = w } }
    }
    #[inline(always)] fn push_frame(&mut self, e: Entry) { self.set_frame(self.nf, e); self.nf += 1 }
    #[inline(always)] fn pop_frame(&mut self) -> Option<Entry> {
        if self.nf == 0 { return None }
        self.nf -= 1;
        Some(self.frame(self.nf))
    }
}
