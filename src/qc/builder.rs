//! Building one prototype: the one home of emitting, patching, constant deduplication, nested
//! prototypes, upvalue descriptors and sites. The Rust bootstrap compiler and the compiler
//! primitives QuenchCode compilers call (`emit`, `const`, `child`, ...) both build through it.

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

use crate::op::{Ins, NAMES, Op};
use crate::proto::{Proto, UpvalDesc, VarKind, VarNote};
use crate::value::Value;

/// The most registers a frame can name: `a` is one byte.
pub const MAX_REGS: usize = u8::MAX as usize;
/// The most constants, nested prototypes or sites a prototype can index: a 16-bit field.
pub const MAX_INDEX: usize = u16::MAX as usize;

#[derive(Default)]
pub struct Builder {
    pub proto: Proto,
    /// Each constant's index, by its value word: one copy of each constant.
    const_index: HashMap<u64, u16, BuildHasherDefault<WordHasher>>,
    /// The source line instructions emitted now belong to.
    line: u32,
}

/// Hashes a value word by one multiplication (Fibonacci hashing): the keys are the compiler's own
/// constants, so no flooding defense is needed, and SipHash cost more than the rest of `constant`.
#[derive(Default)]
pub struct WordHasher(u64);

/// 2^64 / φ, odd: spreads consecutive words over the high bits the table reads.
const FIBONACCI: u64 = 0x9E37_79B9_7F4A_7C15;

impl Hasher for WordHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        bytes.iter().for_each(|&b| self.write_u64(u64::from(b)));
    }
    fn write_u64(&mut self, w: u64) {
        self.0 = (self.0 ^ w).wrapping_mul(FIBONACCI);
    }
}

/// The op called `name` in op.rs.
pub fn op_named(name: &[u8]) -> Option<Op> {
    NAMES.iter().position(|n| n.as_bytes() == name).and_then(|i| Op::from_u8(i as u8))
}

/// The jump offset `d` that reaches `target` from the instruction at `pc`.
pub fn offset(pc: usize, target: usize) -> u16 {
    (target as isize - (pc as isize + 1)) as i16 as u16
}

fn index(n: usize, what: &str) -> Result<u16, String> {
    u16::try_from(n).ok().filter(|&i| (i as usize) < MAX_INDEX).ok_or_else(|| format!("qc: too many {what}"))
}

impl Builder {
    pub fn new(name: &str, params: u8, vararg: bool) -> Builder {
        let mut b = Builder::default();
        b.start(name, params, vararg);
        b
    }

    /// Starts prototype `name` in this builder, whose buffers keep the capacity of the prototypes
    /// it finished before.
    pub fn start(&mut self, name: &str, params: u8, vararg: bool) {
        let p = &mut self.proto;
        (p.params, p.vararg, p.regs, p.sites, self.line) = (params, vararg, params, 0, 0);
        p.name = name.into();
    }

    /// The source line of the instructions emitted now.
    pub fn line(&self) -> u32 {
        self.line
    }

    /// Sets the source line of the instructions emitted from now on.
    pub fn set_line(&mut self, line: u32) {
        self.line = line;
    }

    /// Records the description of operand `slot` of the instruction at `pc`.
    pub fn note(&mut self, pc: usize, slot: u8, kind: VarKind, name: &str) {
        let pc = u32::try_from(pc).expect("a pc fits a note");
        let names = &mut self.proto.names;
        let start = names.len() as u32;
        names.push_str(name);
        self.proto.notes.push(VarNote { pc, slot, kind, name: (start, names.len() as u32) });
    }

    pub fn pc(&self) -> usize {
        self.proto.code.len()
    }

    pub fn emit(&mut self, op: Op, a: u8, b: u16, c: u16, d: u16) -> usize {
        self.proto.code.push(Ins::new(op, a, b, c, d));
        self.proto.lines.push(self.line);
        self.pc() - 1
    }

    pub fn patch_d(&mut self, pc: usize, d: u16) {
        let i = self.proto.code[pc];
        let op = Op::from_u8(i.code()).expect("an emitted op");
        self.proto.code[pc] = Ins::new(op, i.a() as u8, i.b() as u16, i.c() as u16, d);
    }

    /// Points the jump at `pc` to `target`.
    pub fn patch_to(&mut self, pc: usize, target: usize) {
        self.patch_d(pc, offset(pc, target));
    }

    pub fn constant(&mut self, v: Value) -> Result<u16, String> {
        if let Some(&i) = self.const_index.get(&v.0) {
            return Ok(i);
        }
        let i = index(self.proto.consts.len(), "constants")?;
        self.proto.consts.push(v);
        self.const_index.insert(v.0, i);
        Ok(i)
    }

    pub fn child(&mut self, p: Proto) -> Result<u16, String> {
        let i = index(self.proto.protos.len(), "nested functions")?;
        self.proto.protos.push(Box::new(p));
        Ok(i)
    }

    pub fn upval(&mut self, d: UpvalDesc) -> Result<u8, String> {
        let i = u8::try_from(self.proto.upvals.len()).map_err(|_| "qc: too many upvalues".to_string())?;
        self.proto.upvals.push(d);
        Ok(i)
    }

    /// A fresh inline-cache site.
    pub fn site(&mut self) -> Result<u16, String> {
        let s = index(self.proto.sites as usize, "sites")?;
        self.proto.sites += 1;
        Ok(s)
    }

    /// Makes room for `n` registers.
    pub fn reserve(&mut self, n: usize) -> Result<(), String> {
        if n > MAX_REGS {
            return Err(format!("qc: function {} needs more than {MAX_REGS} registers", self.proto.name));
        }
        self.proto.regs = self.proto.regs.max(n as u8);
        Ok(())
    }

    /// The prototype built, each table at its exact size; the builder's buffers stay, empty, for
    /// the next `start`.
    pub fn finish(&mut self) -> Proto {
        self.const_index.clear();
        let p = &mut self.proto;
        Proto {
            code: exact(&mut p.code),
            consts: exact(&mut p.consts),
            protos: exact(&mut p.protos),
            upvals: exact(&mut p.upvals),
            lines: exact(&mut p.lines),
            notes: exact(&mut p.notes),
            names: exact_str(&mut p.names),
            name: std::mem::take(&mut p.name),
            source: std::mem::take(&mut p.source),
            ..*p
        }
    }
}

/// `s` copied into a string of exactly its length, `s` left empty with its capacity.
fn exact_str(s: &mut String) -> String {
    let out = s.as_str().into();
    s.clear();
    out
}

/// `v`'s items moved into a vector of exactly their count, `v` left empty with its capacity.
fn exact<T>(v: &mut Vec<T>) -> Vec<T> {
    let mut out = Vec::with_capacity(v.len());
    out.append(v);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constants_dedupe_and_jumps_patch() {
        let mut b = Builder::new("t", 0, false);
        assert_eq!(b.constant(Value::int(7)).unwrap(), 0);
        assert_eq!(b.constant(Value::float(7.0)).unwrap(), 1);
        assert_eq!(b.constant(Value::int(7)).unwrap(), 0);
        let j = b.emit(Op::Jmp, 0, 0, 0, 0);
        b.emit(Op::Return0, 0, 0, 0, 0);
        b.patch_to(j, 0);
        assert_eq!(b.proto.code[j].sd(), -1);
        assert_eq!(op_named(b"TailCall"), Some(Op::TailCall));
        assert_eq!(op_named(b"Nope"), None);
    }
}
