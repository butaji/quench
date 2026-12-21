//! The bytecode VM. Its frame stack holds suspended activations: each is a closure, its resume pc,
//! its register base, and the register that receives the value the activation above it returns. A
//! `reset` pushes a frame marked `delim`. Calls and returns never recurse on the Rust stack. `shift`
//! copies the frames above the nearest delimiter, with their registers, into a `Kont`; applying a
//! `Kont` reinstates a fresh copy, so continuations are multi-shot.

use std::cell::RefCell;
use std::rc::Rc;

use super::bc::{Arg, Code, Insn};
use super::ops::{OPS, block};
use super::{Value, show};

/// A closure: its code (an index into the program's code arena), and the values it captured.
pub struct Clo { pub code: u32, pub env: RefCell<Vec<Value>> }

/// A suspended activation; `delim` marks the delimiter of a `reset` or of a continuation application.
struct Entry { clo: Rc<Clo>, pc: usize, base: usize, ret: u16, delim: bool }

/// A captured continuation: the registers and frames above a delimiter, and the shift's activation
/// (`live`, whose `ret` is the register that receives the value passed to the continuation).
pub struct Kont { regs: Vec<Value>, frames: Vec<Entry>, live: Entry }

/// What an instruction does to the control; `Done` and `Error` leave the value in `Vm::out` or the
/// message in `Vm::err`, so a flow is one word and returns in a register.
enum Flow { Next, Done, Error }

struct Vm<'a> { codes: &'a [Code], code: &'a Code, regs: Vec<Value>, frames: Vec<Entry>, cur: Rc<Clo>, pc: usize, base: usize, out: Value, err: String }

/// Runs the program `codes[top]` to its value.
pub fn run(codes: &[Code], top: u32) -> Result<Value, String> {
    let code = &codes[top as usize];
    let cur = Rc::new(Clo { code: top, env: RefCell::new(Vec::new()) });
    let mut m = Vm { codes, code, regs: vec![Value::Nil; code.nregs], frames: Vec::new(), cur, pc: 0, base: 0, out: Value::Nil, err: String::new() };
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

impl Vm<'_> {
    #[inline(always)]
    fn exec(&mut self, insn: &Insn) -> Flow {
        match insn {
            Insn::Load { dst, src } => { let v = self.load(src); self.set(*dst, v) }
            Insn::Prim { op, dst, args, env } => return self.put(*dst, self.prim(*op, args, *env)),
            Insn::Get { dst, p, i } => return self.put(*dst, self.get(p, i)),
            Insn::Put { dst, p, i, v } => {
                let x = self.load(v);
                let r = self.put_cell(p, i, x.clone()).map(|()| x);
                return self.put(*dst, r);
            }
            Insn::IntRR { op, f, dst, a, b } => {
                let v = match (self.reg_int(*a), self.reg_int(*b)) {
                    (Some(x), Some(y)) => Ok(Value::Int(f(x, y))),
                    _ => self.prim(*op, &[Arg::Reg(*a), Arg::Reg(*b)], false),
                };
                return self.put(*dst, v);
            }
            Insn::IntRI { op, f, dst, a, imm } => {
                let v = match self.reg_int(*a) {
                    Some(x) => Ok(Value::Int(f(x, *imm))),
                    None => OPS[*op as usize].2(&[&self.regs[self.base + *a as usize], &Value::Int(*imm)]),
                };
                return self.put(*dst, v);
            }
            Insn::Flt2 { op, f, dst, a, b } => {
                let v = match (self.flt_of(a), self.flt_of(b)) {
                    (Some(x), Some(y)) => Ok(f(x, y)),
                    _ => self.prim(*op, &[a.clone(), b.clone()], true),
                };
                return self.put(*dst, v);
            }
            Insn::Make { dst, code, caps } => {
                let env = RefCell::new(caps.iter().map(|a| self.load(a)).collect());
                self.set(*dst, Value::Clo(Rc::new(Clo { code: *code, env })))
            }
            Insn::Patch { clo, slot, src } => {
                let v = self.load(&Arg::Reg(*src));
                if let Value::Clo(c) = &self.regs[self.base + *clo as usize] { c.env.borrow_mut()[*slot as usize] = v }
            }
            Insn::Fail(n) => return self.fault(format!("unbound {n}")),
            Insn::Jump { to } => self.pc = *to,
            Insn::JumpIfFalse { c, to } => if !self.truthy(c) { self.pc = *to },
            Insn::Call { dst, f, args } => {
                let f = self.load(f);
                let delim = matches!(f, Value::Kont(_));
                self.frames.push(Entry { clo: self.cur.clone(), pc: self.pc, base: self.base, ret: *dst, delim });
                let at = self.push_args(args);
                return self.apply(f, at);
            }
            Insn::TailCall { f, args } => {
                let f = self.load(f);
                let at = self.push_args(args);
                // The arguments move down over the frame they replace.
                self.regs.drain(self.base..at);
                if let (Value::Kont(_), Some(e)) = (&f, self.frames.last_mut()) { e.delim = true }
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
                self.code = &self.codes[self.cur.code as usize];
                self.set(e.ret, v)
            }
            Insn::Reset { dst, f } => {
                let f = self.load(f);
                self.frames.push(Entry { clo: self.cur.clone(), pc: self.pc, base: self.base, ret: *dst, delim: true });
                let at = self.regs.len();
                return self.apply(f, at);
            }
            Insn::Shift { dst, f } => return self.shift(*dst, self.load(f)),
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

    /// Applies `f` to the arguments in the registers from `at` on.
    #[inline(always)]
    fn apply(&mut self, f: Value, at: usize) -> Flow {
        let n = self.regs.len() - at;
        match f {
            Value::Clo(c) if self.codes[c.code as usize].params == n => {
                let code = &self.codes[c.code as usize];
                self.regs.resize_with(at + code.nregs, || Value::Nil);
                (self.base, self.pc, self.cur, self.code) = (at, 0, c, code);
                Flow::Next
            }
            Value::Kont(k) if n == 1 => {
                let v = self.regs.pop().unwrap_or(Value::Nil);
                self.reinstate(&k, v);
                Flow::Next
            }
            other => self.fault(format!("cannot apply {} to {n} operands", show(&other))),
        }
    }

    /// Captures the frames above the nearest delimiter, and calls `f` on the continuation as the body
    /// of the reset: the delimiter stays, now the caller of `f`.
    fn shift(&mut self, dst: u16, f: Value) -> Flow {
        let Some(i) = self.frames.iter().rposition(|e| e.delim) else { return self.fault("shift outside reset".into()) };
        let cut = self.frames[i].base + self.codes[self.frames[i].clo.code as usize].nregs;
        let regs = self.regs.split_off(cut);
        let frames = self.frames.split_off(i + 1).into_iter().map(|e| Entry { base: e.base - cut, ..e }).collect();
        self.frames[i].delim = false;
        let live = Entry { clo: self.cur.clone(), pc: self.pc, base: self.base - cut, ret: dst, delim: false };
        let at = self.regs.len();
        self.regs.push(Value::Kont(Rc::new(Kont { regs, frames, live })));
        self.apply(f, at)
    }

    /// Puts a copy of the continuation `k` on top of the stack and resumes its shift with `v`.
    fn reinstate(&mut self, k: &Kont, v: Value) {
        let r = self.regs.len();
        self.regs.extend(k.regs.iter().cloned());
        self.frames.extend(k.frames.iter().map(|e| Entry { clo: e.clo.clone(), pc: e.pc, base: e.base + r, ret: e.ret, delim: false }));
        (self.cur, self.pc, self.base) = (k.live.clo.clone(), k.live.pc, k.live.base + r);
        self.code = &self.codes[self.cur.code as usize];
        self.set(k.live.ret, v);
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
        let v = block(&p)?.borrow().get(i).cloned();
        v.ok_or_else(|| "block index out of range".into())
    }

    #[inline]
    fn put_cell(&self, p: &Arg, i: &Arg, x: Value) -> Result<(), String> {
        let i = self.index(i)?;
        let p = self.load(p);
        let mut cells = block(&p)?.borrow_mut();
        *cells.get_mut(i).ok_or("block index out of range")? = x;
        Ok(())
    }

    /// Runs op `op` on the operands, borrowed in place: no copy of a value crosses into the op. The
    /// captured variables are borrowed only when `env` says an operand is one.
    #[inline(always)]
    fn prim(&self, op: u16, args: &[Arg], env: bool) -> Result<Value, String> {
        let env = env.then(|| self.cur.env.borrow());
        let at = |a: &Arg| match a {
            Arg::Reg(r) => &self.regs[self.base + *r as usize],
            Arg::Env(i) => &env.as_ref().map_or(&[][..], |e| &e[..])[*i as usize],
            Arg::Const(k) => &self.code.consts[*k as usize],
        };
        let f = OPS[op as usize].2;
        match args {
            [] => f(&[]),
            [a] => f(&[at(a)]),
            [a, b] => f(&[at(a), at(b)]),
            [a, b, c] => f(&[at(a), at(b), at(c)]),
            _ => Err("an op takes at most three operands".into()),
        }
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

    #[inline(always)]
    fn reg_int(&self, r: u16) -> Option<i64> {
        int(&self.regs[self.base + r as usize])
    }

    #[inline(always)]
    fn int_of(&self, a: &Arg) -> Option<i64> {
        match a {
            Arg::Reg(r) => self.reg_int(*r),
            Arg::Const(k) => int(&self.code.consts[*k as usize]),
            Arg::Env(i) => int(&self.cur.env.borrow()[*i as usize]),
        }
    }

    #[inline(always)]
    fn flt_of(&self, a: &Arg) -> Option<f64> {
        match a {
            Arg::Reg(r) => match &self.regs[self.base + *r as usize] { Value::Float(f) => Some(*f), _ => None },
            Arg::Const(k) => match &self.code.consts[*k as usize] { Value::Float(f) => Some(*f), _ => None },
            Arg::Env(i) => match &self.cur.env.borrow()[*i as usize] { Value::Float(f) => Some(*f), _ => None },
        }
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
            Arg::Env(i) => return self.cur.env.borrow()[*i as usize].clone(),
        };
        if let Value::Int(i) = v { Value::Int(*i) } else { v.clone() }
    }

    /// Stores `v` in register `r`.
    #[inline]
    fn set(&mut self, r: u16, v: Value) {
        std::mem::replace(&mut self.regs[self.base + r as usize], v).release();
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
