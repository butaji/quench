//! Runs the tree. A value is a 64-bit word and an address is a real address, as in the machine code that qx makes.
use crate::read::{Function, Node, Op, Program};
use std::{cell::Cell, panic::{AssertUnwindSafe, catch_unwind, resume_unwind}};

/// Zeroed memory that is never given back.
pub fn room(size: u64) -> u64 { Box::leak(vec![0u64; size.div_ceil(8) as usize].into_boxed_slice()).as_ptr() as u64 }

/// 8 bytes of length, then the bytes and a trailing 0.
pub fn text(t: &[u8]) -> u64 {
    let at = room(9 + t.len() as u64);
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
    for (i, a) in args.iter().enumerate() { set(sp + 8 + 8 * i as u64, text(a.as_bytes()) + 8) }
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
                Node::Machine(Op::Vals | Op::Functions, _) => { eprintln!("seed: vals and functions are only in machine code"); std::process::exit(1) }
                Node::Machine(op, args) => {
                    let of = |i: usize| self.eval(&args[i], frame, next);
                    let a = of(0);
                    return match (op, args.len()) { (_, 1) => self.one(*op, a), (_, 2) => { let b = self.eval(&args[1], frame, unsafe { next.add(1) }); self.two(*op, a, b, next) } _ => store(*op, a.wrapping_add(of(1)), of(2)) }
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
            Op::Ctz => a.trailing_zeros() as u64,
            Op::Fsqrt => f.sqrt().to_bits(),
            Op::Float => (a as i64 as f64).to_bits(),
            Op::Trunc => if f >= -9223372036854775808.0 && f < 9223372036854775808.0 { f as i64 as u64 } else { 1 << 63 },
            Op::Floor => f.floor().to_bits(),
            Op::Rarely => a,
            Op::Fresh => {
                let at = self.fresh.get();
                let to = at + a.next_multiple_of(8);
                if to > self.fresh_end { eprintln!("seed: too much fresh memory"); std::process::exit(1) }
                self.fresh.set(to);
                at
            }
            // Words of 0; nothing collects here, so they are like all others.
            Op::Frame => { let at = self.one(Op::Fresh, a * 8); unsafe { std::ptr::write_bytes(at as *mut u64, 0, a as usize) }; at }
            Op::Throw => resume_unwind(Box::new(Thrown(a))),
            _ => unreachable!(),
        }
    }

    fn two(&self, op: Op, a: u64, b: u64, next: *mut u64) -> u64 {
        let (x, y, f, g) = (a as i64, b as i64, f64::from_bits(a), f64::from_bits(b));
        let at = a.wrapping_add(b);
        unsafe { match op {
            Op::Single => if b == 0 { (f32::from_bits(a as u32) as f64).to_bits() } else { (f64::from_bits(a) as f32).to_bits() as u64 },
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

/// The system calls used by the QC runtime, with Linux syscall numbers.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn sys(a: &[u64]) -> u64 {
    let at = |i: usize| a.get(i).copied().unwrap_or(0);
    let said: u64;
    unsafe {
        std::arch::asm!("syscall", inlateout("rax") at(0) => said, in("rdi") at(1), in("rsi") at(2), in("rdx") at(3), in("r10") at(4), in("r8") at(5), in("r9") at(6),
            lateout("rcx") _, lateout("r11") _, options(nostack))
    }
    said
}

#[cfg(target_os = "macos")]
fn sys(a: &[u64]) -> u64 {
    use std::{ffi::c_void, process};
    unsafe extern "C" {
        fn read(fd: i32, buf: *mut c_void, n: usize) -> isize;
        fn write(fd: i32, buf: *const c_void, n: usize) -> isize;
        fn open(path: *const i8, flags: i32, ...) -> i32;
        fn close(fd: i32) -> i32;
        fn lseek(fd: i32, offset: i64, whence: i32) -> i64;
        fn mmap(addr: *mut c_void, len: usize, prot: i32, flags: i32, fd: i32, offset: i64) -> *mut c_void;
        fn munmap(addr: *mut c_void, len: usize) -> i32;
        fn clock_gettime(clock: i32, time: *mut Timespec) -> i32;
    }
    #[repr(C)] struct Timespec { sec: i64, nsec: i64 }
    let at = |i: usize| a.get(i).copied().unwrap_or(0);
    let failed = u64::MAX;
    unsafe {
        match at(0) {
            0 => read(at(1) as i32, at(2) as *mut c_void, at(3) as usize) as u64,
            1 => write(at(1) as i32, at(2) as *const c_void, at(3) as usize) as u64,
            2 => {
                // QC passes Linux O_* bits. Translate the subset the image
                // writer uses to their Darwin values.
                let linux = at(2) as i32;
                let flags = (linux & 3)
                    | (if linux & 64 != 0 { 0x200 } else { 0 })
                    | (if linux & 512 != 0 { 0x400 } else { 0 });
                open(at(1) as *const i8, flags, at(3) as i32) as i64 as u64
            }
            3 => close(at(1) as i32) as i64 as u64,
            8 => lseek(at(1) as i32, at(2) as i64, at(3) as i32) as u64,
            9 => {
                let (addr, len, prot, flags, fd, offset) = (at(1), at(2), at(3) as i32, at(4), at(5) as i32, at(6) as i64);
                // program() checks where the non-destructive hint landed.
                let df = if flags & 0x20 != 0 { 0x1002 } else { 2 };
                mmap(addr as *mut c_void, len as usize, prot, df, fd, offset) as u64
            }
            11 => munmap(at(1) as *mut c_void, at(2) as usize) as i64 as u64,
            228 => {
                let mut ts = Timespec { sec: 0, nsec: 0 };
                // Linux clock id 2 is CLOCK_PROCESS_CPUTIME_ID, used by Lua's os.clock.
                // Darwin assigns that clock id 12.
                let id = match at(1) { 2 => 12, n => n as i32 };
                if clock_gettime(id, &mut ts) != 0 { failed } else { *(at(2) as *mut u64) = ts.sec as u64; *((at(2) + 8) as *mut u64) = ts.nsec as u64; 0 }
            }
            231 => process::exit(at(1) as i32),
            _ => failed,
        }
    }
}
