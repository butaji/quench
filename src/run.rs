//! Runs the tree. A value is a 64-bit word and an address is a real address, as in the machine code that qx makes.
use crate::read::{Function, Node, Op, Program};
use std::{cell::Cell, panic::{AssertUnwindSafe, catch_unwind, resume_unwind}};

/// Zeroed memory that is never given back.
pub fn room(size: u64) -> u64 { Box::leak(vec![0u64; size.div_ceil(8) as usize].into_boxed_slice()).as_ptr() as u64 }

/// 8 bytes of length, then the bytes.
pub fn text(t: &[u8]) -> u64 {
    let at = room(8 + t.len() as u64);
    unsafe { *(at as *mut u64) = t.len() as u64; std::ptr::copy_nonoverlapping(t.as_ptr(), (at + 8) as *mut u8, t.len()) }
    at
}

struct Thrown(u64);

/// `fresh` memory lies on a stack of its own; a call gives back what it took.
struct Run<'p> { functions: &'p [Function], end: *mut u64, fresh: Cell<u64>, fresh_end: u64 }

const STACK: usize = 1 << 27;
const LOOPS: usize = 8;

/// A constant expression.
pub fn value(e: &Node) -> u64 {
    let mut frame = [0u64; 64];
    let at = frame.as_mut_ptr();
    Run { functions: &[], end: at, fresh: Cell::new(0), fresh_end: 0 }.eval(e, at, unsafe { at.add(32) })
}

/// Calls main with the address of the number of arguments and then the arguments, as Linux starts a program.
pub fn started(p: &Program, args: &[String]) -> i32 {
    let said = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| if p.payload().downcast_ref::<Thrown>().is_none() { said(p) }));
    let sp = room(8 * (args.len() as u64 + 3));
    set(sp, args.len() as u64);
    for (i, a) in args.iter().enumerate() { set(sp + 8 + 8 * i as u64, text(&[a.as_bytes(), &[0]].concat()) + 8) }
    let (stack, fresh) = (room(8 * STACK as u64), room(8 * STACK as u64));
    let at = stack as *mut u64;
    let run = Run { functions: &p.functions, end: unsafe { at.add(STACK - (1 << 16)) }, fresh: Cell::new(fresh), fresh_end: fresh + 8 * STACK as u64 };
    set(stack, sp);
    match catch_unwind(AssertUnwindSafe(|| run.call(p.main, at))) {
        Ok(v) => v as i32,
        Err(e) => { if let Some(Thrown(v)) = e.downcast_ref() { eprintln!("seed: nothing catches {v:#x}") } 1 }
    }
}

fn set(at: u64, v: u64) { unsafe { *(at as *mut u64) = v } }

impl<'p> Run<'p> {
    /// The arguments are the first slots of FRAME.
    fn call(&self, f: usize, frame: *mut u64) -> u64 {
        let f = &self.functions[f];
        let next = unsafe { frame.add(f.slots) };
        if next >= self.end { eprintln!("seed: too many calls inside each other, in {}", f.name); std::process::exit(1) }
        let fresh = self.fresh.get();
        let v = self.eval(&f.body, frame, next);
        self.fresh.set(fresh);
        v
    }

    /// Values go to NEXT and behind, where no frame is yet.
    fn values(&self, es: &'p [Node], frame: *mut u64, next: *mut u64) {
        for (i, e) in es.iter().enumerate() { unsafe { let v = self.eval(e, frame, next.add(i)); *next.add(i) = v } }
    }

    /// NEXT is the first word behind the frame that is free.
    fn eval(&self, mut e: &'p Node, frame: *mut u64, mut next: *mut u64) -> u64 {
        let mut loops = [std::ptr::null::<Node>(); LOOPS];
        loop {
            match e {
                Node::Const(v) => return *v,
                Node::Var(i) => return unsafe { *frame.add(*i) },
                Node::Let(sets, body) => { for (i, v) in sets { let v = self.eval(v, frame, next); unsafe { *frame.add(*i) = v } } e = body }
                Node::Do(before, end) => { for b in before { self.eval(b, frame, next); } e = end }
                Node::If(c, a, b) => e = if self.eval(c, frame, next) != 0 { a } else { b },
                Node::Loop(depth, body) => { loops[*depth] = &raw const **body; e = body }
                Node::Again(depth) => e = unsafe { &*loops[*depth] },
                Node::Call(f, args, last) => {
                    self.values(args, frame, next);
                    if !last { return self.call(*f, next) }
                    (e, next) = self.jump(*f, args.len(), frame, next);
                }
                Node::Calls(args, last) => {
                    self.values(args, frame, next);
                    let (f, args) = (unsafe { *next } as usize, args.len() - 1);
                    let Some(to) = self.functions.get(f) else { eprintln!("seed: {f:#x} is no function"); std::process::exit(1) };
                    for i in args..to.params { unsafe { *next.add(1 + i) = 0 } }
                    let from = unsafe { next.add(1) };
                    if !last { return self.call(f, from) }
                    (e, next) = self.jump(f, to.params, frame, from);
                }
                Node::Machine(Op::Sys, args) => { self.values(args, frame, next); return sys(unsafe { std::slice::from_raw_parts(next, args.len()) }) }
                Node::Machine(Op::Vals | Op::Frame | Op::Functions, _) => { eprintln!("seed: vals, frame and functions are only in machine code"); std::process::exit(1) }
                Node::Machine(op, args) => {
                    let of = |i: usize| self.eval(&args[i], frame, next);
                    let a = of(0);
                    return match (op, args.len()) { (_, 1) => self.one(*op, a), (_, 2) => { unsafe { *next = a }; let b = self.eval(&args[1], frame, unsafe { next.add(1) }); self.two(*op, a, b, next) } _ => store(*op, a.wrapping_add(of(1)), of(2)) }
                }
            }
        }
    }

    /// The last call of a function takes its caller's frame.
    fn jump(&self, f: usize, args: usize, frame: *mut u64, from: *mut u64) -> (&'p Node, *mut u64) {
        let f = &self.functions[f];
        unsafe { std::ptr::copy(from, frame, args); (&f.body, frame.add(f.slots)) }
    }

    fn one(&self, op: Op, a: u64) -> u64 {
        let f = f64::from_bits(a);
        match op {
            Op::Fsqrt => f.sqrt().to_bits(),
            Op::Float => (a as i64 as f64).to_bits(),
            Op::Trunc => if f >= -9223372036854775808.0 && f < 9223372036854775808.0 { f as i64 as u64 } else { 1 << 63 },
            Op::Floor => f.floor().to_bits(),
            Op::Fresh => {
                let at = self.fresh.get();
                let to = at + a.next_multiple_of(8);
                if to > self.fresh_end { eprintln!("seed: too much fresh memory"); std::process::exit(1) }
                self.fresh.set(to);
                at
            }
            Op::Throw => resume_unwind(Box::new(Thrown(a))),
            _ => unreachable!(),
        }
    }

    fn two(&self, op: Op, a: u64, b: u64, next: *mut u64) -> u64 {
        let (x, y, f, g) = (a as i64, b as i64, f64::from_bits(a), f64::from_bits(b));
        let at = a.wrapping_add(b);
        unsafe { match op {
            Op::Load1 => (*(at as *const u8)).into(),
            Op::Load2 => (at as *const u16).read_unaligned().into(),
            Op::Load4 => (at as *const u32).read_unaligned().into(),
            Op::Load8 => (at as *const u64).read_unaligned(),
            Op::Add => at,
            Op::Sub => a.wrapping_sub(b),
            Op::Mul => a.wrapping_mul(b),
            Op::Div => x.wrapping_div(y) as u64,
            Op::Rem => x.wrapping_rem(y) as u64,
            Op::Mulh => ((i128::from(x) * i128::from(y)) >> 64) as u64,
            Op::And => a & b,
            Op::Or => a | b,
            Op::Xor => a ^ b,
            Op::Shl => a.wrapping_shl(b as u32),
            Op::Shr => a.wrapping_shr(b as u32),
            Op::Sar => x.wrapping_shr(b as u32) as u64,
            Op::Eq => (a == b).into(),
            Op::Ne => (a != b).into(),
            Op::Lt => (x < y).into(),
            Op::Gt => (x > y).into(),
            Op::Le => (x <= y).into(),
            Op::Ge => (x >= y).into(),
            Op::Ult => (a < b).into(),
            Op::Fadd => (f + g).to_bits(),
            Op::Fsub => (f - g).to_bits(),
            Op::Fmul => (f * g).to_bits(),
            Op::Fdiv => (f / g).to_bits(),
            Op::Feq => (f == g).into(),
            Op::Flt => (f < g).into(),
            Op::Fle => (f <= g).into(),
            Op::Catch => {
                *next = b;
                let fresh = self.fresh.get();
                match catch_unwind(AssertUnwindSafe(|| self.call(a as usize, next))) {
                    Ok(v) => v,
                    Err(e) => { self.fresh.set(fresh); match e.downcast::<Thrown>() { Ok(t) => t.0, Err(e) => resume_unwind(e) } }
                }
            }
            _ => unreachable!(),
        } }
    }
}

fn store(op: Op, at: u64, v: u64) -> u64 {
    unsafe { match op {
        Op::Store1 => *(at as *mut u8) = v as u8,
        Op::Store2 => (at as *mut u16).write_unaligned(v as u16),
        Op::Store4 => (at as *mut u32).write_unaligned(v as u32),
        _ => (at as *mut u64).write_unaligned(v),
    } }
    v
}

/// A Linux system call: its number and up to 6 arguments.
fn sys(a: &[u64]) -> u64 {
    let at = |i: usize| a.get(i).copied().unwrap_or(0);
    let said: u64;
    unsafe {
        std::arch::asm!("syscall", inlateout("rax") at(0) => said, in("rdi") at(1), in("rsi") at(2), in("rdx") at(3), in("r10") at(4), in("r8") at(5), in("r9") at(6),
            lateout("rcx") _, lateout("r11") _, options(nostack))
    }
    said
}
