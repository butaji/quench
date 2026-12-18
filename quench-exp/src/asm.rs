//! A tiny assembler: builds a `Proto` from instructions and constants, to run the interpreter
//! without a compiler (tests, micro-measurements, bootstrapping).

use crate::op::{Ins, Op};
use crate::proto::{Proto, UpvalDesc};
use crate::value::Value;

pub struct Asm {
    p: Proto,
}

impl Asm {
    pub fn new(name: &str, regs: u8) -> Asm {
        Asm { p: Proto { name: name.into(), source: name.into(), regs, ..Proto::default() } }
    }
    pub fn params(mut self, n: u8, vararg: bool) -> Asm {
        self.p.params = n;
        self.p.vararg = vararg;
        self
    }
    pub fn upval(mut self, in_stack: bool, index: u8) -> Asm {
        self.p.upvals.push(UpvalDesc { in_stack, index });
        self
    }
    /// Adds constant `v`; its index.
    pub fn k(&mut self, v: Value) -> i32 {
        self.p.consts.push(v);
        self.p.consts.len() as i32 - 1
    }
    /// A new inline-cache site; its index.
    pub fn site(&mut self) -> i32 {
        self.p.sites += 1;
        i32::from(self.p.sites) - 1
    }
    pub fn proto(&mut self, p: Box<Proto>) -> i32 {
        self.p.protos.push(p);
        self.p.protos.len() as i32 - 1
    }
    /// The index of the next instruction.
    pub fn here(&self) -> usize {
        self.p.code.len()
    }
    /// Appends `op a b c d` (b, c, d may be negative: signed fields); its index.
    pub fn op(&mut self, op: Op, a: i32, b: i32, c: i32, d: i32) -> usize {
        self.p.code.push(Ins::new(op, a as u8, b as u16, c as u16, d as u16));
        self.p.lines.push(self.p.code.len() as u32);
        self.p.code.len() - 1
    }
    /// Points the jump at `at` to instruction `to` (d = to - (at + 1)).
    pub fn patch(&mut self, at: usize, to: usize) {
        let i = self.p.code[at];
        let d = (to as i64 - at as i64 - 1) as i16 as u16;
        self.p.code[at] = Ins::new(Op::from_u8(i.code()).expect("an op"), i.a() as u8, i.b() as u16, i.c() as u16, d);
    }
    pub fn build(self) -> Box<Proto> {
        Box::new(self.p)
    }
}
