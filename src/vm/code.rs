//! Threaded code: what `Fun::load` translates a prototype's instructions into. Each instruction
//! becomes a cell of 64-bit words:
//!
//! ```text
//!   word 0   its handler's address (dispatch is: load it, jump)
//!   word 1   the instruction word itself (its fields are read with byte and half-word loads)
//!   then     the jump target's address (jumps), the constant (ops naming K) and the inline-cache
//!            site (cached ops), in that order
//! ```
//!
//! So a handler finds everything at fixed offsets from its pc: no field shifts, no constant or site
//! index arithmetic, no handler-table load. Jump targets are cell addresses; a cell's size is a
//! function of its op (`words`), so a handler steps to the next cell by a constant.

use super::ops::{operands, specialized};
use super::run::HANDLERS;
use super::site::{Fact, Site};
use crate::op::{COUNT, Ins, Op};
use crate::value::Value;

/// The words every cell starts with: the handler and the instruction.
pub const HEAD: usize = 2;
/// Words of an inline-cache site.
pub const SITE_WORDS: usize = size_of::<Site>() / size_of::<u64>();
const _: () = assert!(SITE_WORDS * size_of::<u64>() == size_of::<Site>());

/// The cell words of an op, implied by its Block's operand leaves (`ops::operands`).
pub struct Operands {
    /// The field naming its constant (`(k X)`), if any.
    pub konst: Option<Field>,
    /// It names a jump target (`(j d)`).
    pub jumps: bool,
    /// It names an inline-cache site (`(s d)`).
    pub cached: bool,
}

#[derive(Clone, Copy)]
pub enum Field {
    B,
    C,
}

/// Each op's `Operands`, by opcode: the layout is read from a table, not computed per cell.
const OPERANDS: [Operands; COUNT] = {
    let mut t = [const { Operands { konst: None, jumps: false, cached: false } }; COUNT];
    let mut i = 0;
    while i < COUNT {
        if let Some(op) = Op::from_u8(i as u8) {
            t[i] = operands(op);
        }
        i += 1;
    }
    t
};

const fn konst_field(op: Op) -> Option<Field> {
    OPERANDS[op as usize].konst
}

#[inline]
pub const fn jumps(op: Op) -> bool {
    OPERANDS[op as usize].jumps
}

pub const fn cached(op: Op) -> bool {
    OPERANDS[op as usize].cached
}

/// The words of `op`'s cell.
pub const fn words(op: Op) -> usize {
    HEAD + jumps(op) as usize + konst_field(op).is_some() as usize + if cached(op) { SITE_WORDS } else { 0 }
}

/// Offset of the constant in a cell of `op`.
#[inline]
pub const fn konst_at(op: Op) -> usize {
    HEAD + jumps(op) as usize
}

/// Offset of the jump target.
pub const TARGET: usize = HEAD;
/// Offset of a cached op's site (after its constant).
pub const SITE: usize = HEAD + 1;

/// A cell, read in place.
#[derive(Clone, Copy)]
pub struct I(pub *const u64);

/// Where the instruction word starts in a cell, in bytes, and its fields (`op.rs`'s layout:
/// op, a, then b, c and d as half-words; little-endian).
pub(crate) const INS_BYTE: usize = (HEAD - 1) * size_of::<u64>();
pub(crate) const A_BYTE: usize = INS_BYTE + 1;
pub(crate) const B_HALF: usize = (INS_BYTE + 2) / 2;
pub(crate) const C_HALF: usize = (INS_BYTE + 4) / 2;
pub(crate) const D_HALF: usize = (INS_BYTE + 6) / 2;

impl I {
    #[inline(always)]
    pub fn a(self) -> usize {
        // SAFETY: a cell has its instruction word at `HEAD - 1`.
        usize::from(unsafe { *self.0.cast::<u8>().add(A_BYTE) })
    }
    #[inline(always)]
    fn half(self, at: usize) -> u16 {
        // SAFETY: as `a`.
        unsafe { *self.0.cast::<u16>().add(at) }
    }
    #[inline(always)]
    pub fn b(self) -> usize {
        usize::from(self.half(B_HALF))
    }
    #[inline(always)]
    pub fn c(self) -> usize {
        usize::from(self.half(C_HALF))
    }
    #[inline(always)]
    pub fn d(self) -> usize {
        usize::from(self.half(D_HALF))
    }
    #[inline(always)]
    pub fn sb(self) -> i64 {
        i64::from(self.half(B_HALF) as i16)
    }
    #[inline(always)]
    pub fn sc(self) -> i64 {
        i64::from(self.half(C_HALF) as i16)
    }
    #[inline(always)]
    pub fn sd(self) -> i64 {
        i64::from(self.half(D_HALF) as i16)
    }
    #[inline(always)]
    pub fn word(self, at: usize) -> u64 {
        // SAFETY: the cell has the word its op lays out at `at`.
        unsafe { *self.0.add(at) }
    }
    #[inline(always)]
    pub fn target(self) -> *const u64 {
        self.word(TARGET) as *const u64
    }
    #[inline(always)]
    pub fn konst(self, op: Op) -> Value {
        Value(self.word(konst_at(op)))
    }
    #[inline(always)]
    pub fn site(self) -> *mut Site {
        // SAFETY: a cached op's cell holds its site at `SITE`.
        unsafe { self.0.add(SITE) as *mut Site }
    }
    pub fn ins(self) -> Ins {
        Ins(self.word(HEAD - 1))
    }
}

/// The handler a cell of `op` starts with: the release table's, or the dev override's (`clif`).
#[cfg(not(feature = "clif"))]
#[inline(always)]
fn handler_word(op: Op) -> u64 {
    HANDLERS[op as usize] as usize as u64
}

#[cfg(feature = "clif")]
#[inline]
fn handler_word(op: Op) -> u64 {
    super::clif::handler_word(op as usize, HANDLERS[op as usize] as usize) as u64
}

/// Points cell `c` at its op's generic handler.
///
/// # Safety
/// `c` must point to a live, translated cell whose first word is writable.
#[inline]
pub unsafe fn generic(c: *mut u64) {
    // SAFETY: `c` is a translated cell, per this function's contract.
    let op = Op::from_u8(I(c).ins().code()).expect("a translated cell's op");
    // SAFETY: as this function's contract.
    unsafe { put(c, handler_word(op)) };
}

/// Sets cell `c`'s handler word to `h`. A cell holding a tier-up stub keeps it: the handler the stub
/// runs becomes `h`, so a specialized entry cell still counts toward its function's region.
///
/// # Safety
/// As [`generic`].
#[inline]
unsafe fn put(c: *mut u64, h: u64) {
    #[cfg(feature = "clif")]
    // SAFETY: as this function's contract.
    if unsafe { super::clif::restub(c, h) } {
        return;
    }
    // SAFETY: a cell starts with its handler word.
    unsafe { *c = h };
}

/// Points cell `c` at its op's variant specialized to `fact`, if the op has one.
///
/// # Safety
/// As [`generic`].
pub unsafe fn specialize(c: *mut u64, fact: Fact) {
    let op = Op::from_u8(I(c).ins().code()).expect("a translated cell's op");
    if let Some(h) = specialized(op, fact) {
        #[cfg(feature = "clif")]
        let h = super::clif::variant_word(op, fact, h as usize);
        // SAFETY: as `generic`.
        unsafe { put(c, h as u64) };
    }
}

/// The threaded code of instructions `ins` (of the function `name`, with constants `consts`), and
/// the word offset where each instruction's cell starts.
pub fn translate(ins: &[Ins], consts: &[Value], name: &str) -> (Box<[u64]>, Box<[u32]>) {
    let ops: Vec<Op> = ins.iter().map(|i| Op::from_u8(i.code()).unwrap_or_else(|| panic!("{name}: unknown opcode"))).collect();
    let mut starts = Vec::with_capacity(ops.len() + 1);
    let mut at = 0;
    for &op in &ops {
        starts.push(at as u32);
        at += words(op);
    }
    starts.push(at as u32);
    let mut code = vec![0u64; at].into_boxed_slice();
    let base = code.as_mut_ptr();
    for (n, (&op, &ins)) in ops.iter().zip(ins).enumerate() {
        let cell = &mut code[starts[n] as usize..starts[n + 1] as usize];
        cell[0] = handler_word(op);
        cell[HEAD - 1] = ins.0;
        if jumps(op) {
            let to = n as isize + 1 + ins.sd();
            assert!((0..ops.len() as isize).contains(&to), "{name}: jump out of the code");
            // SAFETY: a cell start inside the code.
            cell[TARGET] = unsafe { base.add(starts[to as usize] as usize) } as u64;
        }
        if ins.b() == 0 {
            // SAFETY: the cell is a live translated cell.
            unsafe { specialize(cell.as_mut_ptr(), Fact::Open) };
        }
        if let Some(f) = konst_field(op) {
            let k = match f {
                Field::B => ins.b(),
                Field::C => ins.c(),
            };
            let kv = *consts.get(k).unwrap_or_else(|| panic!("{name}: no constant {k}"));
            cell[konst_at(op)] = kv.0;
            if let Some(fact) = Fact::of_constant(kv) {
                // SAFETY: the cell is a live translated cell.
                unsafe { specialize(cell.as_mut_ptr(), fact) };
            }
        }
    }
    for (n, &op) in ops.iter().enumerate() {
        if cached(op) {
            // SAFETY: the site's words are inside the cell; the code is 8-aligned, as `Site` is.
            unsafe { (base.add(starts[n] as usize + SITE) as *mut Site).write(Site::EMPTY) };
        }
    }
    (code, starts.into_boxed_slice())
}
