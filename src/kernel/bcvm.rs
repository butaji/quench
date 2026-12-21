//! The bytecode VM. Its frame stack holds suspended activations: each is a closure, its resume pc,
//! its register base, and the register that receives the value the activation above it returns. A
//! `reset` pushes a frame marked `delim`. Calls and returns never recurse on the Rust stack. `shift`
//! copies the frames above the nearest delimiter, with their registers, into a continuation object;
//! applying one reinstates a fresh copy, so continuations are multi-shot. Closures and continuations
//! are heap objects (`heap.rs`), collected at the safe points between instructions.

use super::bc::{Arg, Code, Insn};
use super::heap::{Heap, Obj, Ptr};
use super::ops::{OPS, OpFn};
use super::{Value, show};

/// A suspended activation; `delim` marks the delimiter of a `reset` or of a continuation application.
pub(super) struct Entry { pub(super) clo: Ptr, pc: usize, base: usize, ret: u16, delim: bool }

/// A captured continuation: the registers and frames above a delimiter, and the shift's activation
/// (`live`, whose `ret` is the register that receives the value passed to the continuation).
pub(super) struct Kont { pub(super) regs: Vec<Value>, pub(super) frames: Vec<Entry>, pub(super) live: Entry }

/// What an instruction does to the control; `Done` and `Error` leave the value in `Vm::out` or the
/// message in `Vm::err`, so a flow is one word and returns in a register.
enum Flow { Next, Done, Error }

struct Vm<'a> { codes: &'a [Code], code: &'a Code, regs: Vec<Value>, frames: Vec<Entry>, heap: Heap, cur: Ptr, pc: usize, base: usize, out: Value, err: String }

/// Runs the program `codes[top]` to its value.
pub fn run(codes: &[Code], top: u32) -> Result<Value, String> {
    let code = &codes[top as usize];
    let mut heap = Heap::default();
    let cur = heap.alloc(Obj::Clo(top, Box::default()));
    let mut m = Vm { codes, code, regs: vec![Value::Nil; code.nregs], frames: Vec::new(), heap, cur, pc: 0, base: 0, out: Value::Nil, err: String::new() };
    loop {
        let code = m.code;
        let insn = &code.insns[m.pc];
        m.pc += 1;
        match m.exec(insn) {
            Flow::Next => {}
            Flow::Done => return Ok(m.out),
            Flow::Error => return Err(m.err),
        }
    }
}

impl<'a> Vm<'a> {
    #[inline(always)]
    fn exec(&mut self, insn: &Insn) -> Flow {
        match insn {
            Insn::Load { dst, src } => { let v = self.load(src); self.set(*dst, v) }
            Insn::Prim { op, dst, args, env } => { let v = self.prim(*op, args, *env); return self.put(*dst, v) }
            Insn::Get { dst, p, i } => { let v = self.get(p, i); return self.put(*dst, v) }
            Insn::Put { dst, p, i, v } => {
                let x = self.load(v);
                let r = self.put_cell(p, i, x.clone()).map(|()| x);
                return self.put(*dst, r);
            }
            Insn::IntRR { op, f, dst, a, b } => {
                if let (Some(x), Some(y)) = (self.reg_int(*a), self.reg_int(*b)) { self.set(*dst, Value::Int(f(x, y))); return Flow::Next }
                let v = self.prim(*op, &[Arg::Reg(*a), Arg::Reg(*b)], false);
                return self.put(*dst, v);
            }
            Insn::IntRI { op, f, dst, a, imm } => {
                if let Some(x) = self.reg_int(*a) { self.set(*dst, Value::Int(f(x, *imm))); return Flow::Next }
                let v = OPS[*op as usize].2(&mut self.heap, &[&self.regs[self.base + *a as usize], &Value::Int(*imm)]);
                return self.put(*dst, v);
            }
            Insn::Br { op, f, a, b, to } => {
                let c = match (self.int_of(a), self.int_of(b)) {
                    (Some(x), Some(y)) => Ok(f(x, y) != 0),
                    _ => self.prim(*op, &[a.clone(), b.clone()], true).map(|v| v.truthy()),
                };
                return match c { Ok(t) => { if !t { self.pc = *to } Flow::Next } Err(e) => self.fault(e) };
            }
            Insn::Flt2 { op, f, dst, a, b } => {
                let v = match (self.flt_of(a), self.flt_of(b)) {
                    (Some(x), Some(y)) => Ok(f(x, y)),
                    _ => self.prim(*op, &[a.clone(), b.clone()], true),
                };
                return self.put(*dst, v);
            }
            Insn::Make { dst, code, caps } => {
                if self.heap.due() { self.collect() }
                let env: Box<[Value]> = caps.iter().map(|a| self.load(a)).collect();
                let p = self.heap.alloc(Obj::Clo(*code, env));
                self.set(*dst, Value::Ptr(p))
            }
            Insn::Patch { clo, slot, src } => {
                let v = self.load(&Arg::Reg(*src));
                if let Value::Ptr(p) = self.regs[self.base + *clo as usize] {
                    if let Obj::Clo(_, env) = self.heap.get_mut(p) { env[*slot as usize] = v }
                }
            }
            Insn::Fail(n) => return self.fault(format!("unbound {n}")),
            Insn::Jump { to } => self.pc = *to,
            Insn::JumpIfFalse { c, to } => if !self.truthy(c) { self.pc = *to },
            Insn::Call { dst, f, args } => {
                let f = self.load(f);
                self.frames.push(Entry { clo: self.cur, pc: self.pc, base: self.base, ret: *dst, delim: false });
                let at = self.push_args(args);
                return self.apply(f, at);
            }
            Insn::TailCall { f, args } => {
                let f = self.load(f);
                let at = self.push_args(args);
                // The arguments move down over the frame they replace.
                self.regs.drain(self.base..at);
                return self.apply(f, self.base);
            }
            Insn::Ret(src) => {
                let v = self.load(src);
                self.regs.truncate(self.base);
                let Some(e) = self.frames.pop() else {
                    self.out = v;
                    return Flow::Done;
                };
                (self.cur, self.pc, self.base) = (e.clo, e.pc, e.base);
                self.code = self.code_of(self.cur);
                self.set(e.ret, v)
            }
            Insn::Reset { dst, f } => {
                let f = self.load(f);
                self.frames.push(Entry { clo: self.cur, pc: self.pc, base: self.base, ret: *dst, delim: true });
                let at = self.regs.len();
                return self.apply(f, at);
            }
            Insn::Shift { dst, f } => {
                if self.heap.due() { self.collect() }
                let f = self.load(f);
                return self.shift(*dst, f);
            }
        }
        Flow::Next
    }

    fn fault(&mut self, e: String) -> Flow { self.err = e; Flow::Error }

    /// Stores `v` in `dst`, or faults with its error.
    #[inline(always)]
    fn put(&mut self, dst: u16, v: Result<Value, String>) -> Flow {
        match v {
            Ok(v) => { self.set(dst, v); Flow::Next }
            Err(e) => self.fault(e),
        }
    }

    /// The code of the closure `p`.
    fn code_of(&self, p: Ptr) -> &'a Code {
        let codes = self.codes;
        match self.heap.get(p) {
            Obj::Clo(c, _) => &codes[*c as usize],
            _ => unreachable!("a frame runs a closure"),
        }
    }

    /// Applies `f` to the arguments in the registers from `at` on.
    #[inline(always)]
    fn apply(&mut self, f: Value, at: usize) -> Flow {
        let n = self.regs.len() - at;
        let Value::Ptr(p) = f else { return self.fault(format!("cannot apply {} to {n} operands", show(&f))) };
        let codes = self.codes;
        match self.heap.get(p) {
            Obj::Clo(c, _) if codes[*c as usize].params == n => {
                let code = &codes[*c as usize];
                for _ in n..code.nregs { self.regs.push(Value::Nil) }
                (self.base, self.pc, self.cur, self.code) = (at, 0, p, code);
                Flow::Next
            }
            Obj::Kont(k) if n == 1 => {
                // The frame that calls the continuation is its delimiter.
                if let Some(e) = self.frames.last_mut() { e.delim = true }
                let v = self.regs.pop().unwrap_or(Value::Nil);
                let r = self.regs.len();
                self.regs.extend(k.regs.iter().cloned());
                self.frames.extend(k.frames.iter().map(|e| Entry { clo: e.clo, pc: e.pc, base: e.base + r, ret: e.ret, delim: false }));
                let (clo, pc, base, ret) = (k.live.clo, k.live.pc, k.live.base + r, k.live.ret);
                (self.cur, self.pc, self.base) = (clo, pc, base);
                self.code = self.code_of(clo);
                self.set(ret, v);
                Flow::Next
            }
            _ => self.fault(format!("cannot apply {} to {n} operands", show(&f))),
        }
    }

    /// Captures the frames above the nearest delimiter, and calls `f` on the continuation as the body
    /// of the reset: the delimiter stays, now the caller of `f`.
    fn shift(&mut self, dst: u16, f: Value) -> Flow {
        let Some(i) = self.frames.iter().rposition(|e| e.delim) else { return self.fault("shift outside reset".into()) };
        let cut = self.frames[i].base + self.code_of(self.frames[i].clo).nregs;
        let regs = self.regs.split_off(cut);
        let frames = self.frames.split_off(i + 1).into_iter().map(|e| Entry { base: e.base - cut, ..e }).collect();
        self.frames[i].delim = false;
        let live = Entry { clo: self.cur, pc: self.pc, base: self.base - cut, ret: dst, delim: false };
        let at = self.regs.len();
        let k = self.heap.alloc(Obj::Kont(Box::new(Kont { regs, frames, live })));
        self.regs.push(Value::Ptr(k));
        self.apply(f, at)
    }

    /// Pushes the values of `args` as the next registers; returns where they start.
    #[inline(always)]
    fn push_args(&mut self, args: &[Arg]) -> usize {
        let at = self.regs.len();
        for a in args {
            let v = self.load(a);
            self.regs.push(v);
        }
        at
    }

    /// The index `i` of a block cell, checked for a non-negative int.
    #[inline(always)]
    fn index(&self, i: &Arg) -> Result<usize, String> {
        self.int_of(i).and_then(|i| usize::try_from(i).ok()).ok_or_else(|| "block index out of range".into())
    }

    #[inline]
    fn get(&self, p: &Arg, i: &Arg) -> Result<Value, String> {
        let i = self.index(i)?;
        let p = self.load(p);
        self.heap.block(&p)?.get(i).cloned().ok_or_else(|| "block index out of range".into())
    }

    #[inline]
    fn put_cell(&mut self, p: &Arg, i: &Arg, x: Value) -> Result<(), String> {
        let i = self.index(i)?;
        let p = self.load(p);
        *self.heap.block_mut(&p)?.get_mut(i).ok_or("block index out of range")? = x;
        Ok(())
    }

    /// Runs op `op` on the operands, borrowed in place. A captured operand lives in the heap, which the
    /// op may grow, so such an op gets copies (`prim_copied`). A safe point comes first.
    #[inline(always)]
    fn prim(&mut self, op: u16, args: &[Arg], env: bool) -> Result<Value, String> {
        if self.heap.due() { self.collect() }
        let f = OPS[op as usize].2;
        if env { return self.prim_copied(f, args) }
        let (regs, consts, base) = (&self.regs, &self.code.consts, self.base);
        let at = |a: &Arg| match a {
            Arg::Reg(r) => &regs[base + *r as usize],
            Arg::Const(k) => &consts[*k as usize],
            Arg::Env(_) => unreachable!("an env operand takes the copying path"),
        };
        match args {
            [] => f(&mut self.heap, &[]),
            [a] => f(&mut self.heap, &[at(a)]),
            [a, b] => f(&mut self.heap, &[at(a), at(b)]),
            [a, b, c] => f(&mut self.heap, &[at(a), at(b), at(c)]),
            _ => Err("an op takes at most three operands".into()),
        }
    }

    fn prim_copied(&mut self, f: OpFn, args: &[Arg]) -> Result<Value, String> {
        let mut v = [Value::Nil, Value::Nil, Value::Nil];
        for (slot, a) in v.iter_mut().zip(args) { *slot = self.load(a) }
        match args.len() {
            0 => f(&mut self.heap, &[]),
            1 => f(&mut self.heap, &[&v[0]]),
            2 => f(&mut self.heap, &[&v[0], &v[1]]),
            3 => f(&mut self.heap, &[&v[0], &v[1], &v[2]]),
            _ => Err("an op takes at most three operands".into()),
        }
    }

    /// The captured variables of the running closure.
    #[inline(always)]
    fn env(&self) -> &[Value] {
        match self.heap.get(self.cur) {
            Obj::Clo(_, env) => env,
            _ => &[],
        }
    }

    #[inline(always)]
    fn reg_int(&self, r: u16) -> Option<i64> {
        int(&self.regs[self.base + r as usize])
    }

    #[inline(always)]
    fn int_of(&self, a: &Arg) -> Option<i64> {
        match a {
            Arg::Reg(r) => self.reg_int(*r),
            Arg::Const(k) => int(&self.code.consts[*k as usize]),
            Arg::Env(i) => int(&self.env()[*i as usize]),
        }
    }

    #[inline(always)]
    fn flt_of(&self, a: &Arg) -> Option<f64> {
        let v = match a {
            Arg::Reg(r) => &self.regs[self.base + *r as usize],
            Arg::Const(k) => &self.code.consts[*k as usize],
            Arg::Env(i) => &self.env()[*i as usize],
        };
        match v { Value::Float(f) => Some(*f), _ => None }
    }

    #[inline(always)]
    fn truthy(&self, a: &Arg) -> bool {
        match a {
            Arg::Reg(r) => self.regs[self.base + *r as usize].truthy(),
            _ => self.load(a).truthy(),
        }
    }

    #[inline(always)]
    fn load(&self, a: &Arg) -> Value {
        let v = match a {
            Arg::Reg(r) => &self.regs[self.base + *r as usize],
            Arg::Const(k) => &self.code.consts[*k as usize],
            Arg::Env(i) => return self.env()[*i as usize].clone(),
        };
        if let Value::Int(i) = v { Value::Int(*i) } else { v.clone() }
    }

    /// Stores `v` in register `r`.
    #[inline]
    fn set(&mut self, r: u16, v: Value) {
        std::mem::replace(&mut self.regs[self.base + r as usize], v).release();
    }

    /// Collects the heap, from the registers, the frames' closures and the running closure.
    fn collect(&mut self) {
        let roots: Vec<Value> = self.frames.iter().map(|e| Value::Ptr(e.clo)).chain([Value::Ptr(self.cur)]).collect();
        self.heap.collect(self.regs.iter().chain(&roots));
    }
}

impl Value {
    /// Drops the value; a number or nil has no drop glue, so the out-of-line drop call is skipped.
    #[inline(always)]
    fn release(self) {
        if matches!(self, Value::Int(_) | Value::Float(_) | Value::Nil) { std::mem::forget(self) } else { drop(self) }
    }
}

fn int(v: &Value) -> Option<i64> {
    if let Value::Int(i) = v { Some(*i) } else { None }
}
