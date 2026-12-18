//! Register code (the default; `QUENCH_DEV=closures` turns it off): a residual function printed as
//! compact instructions over its frame's slots, run by one dispatch loop (`run`) instead of a tree
//! of closures.
//!
//! Every value lives in a frame slot: variables take the slots of their bindings (numbered as in
//! `compile::Scope`), and temporaries take the slots above them until their use ends. So the
//! collector's roots are the stack, as for the closures, and a call's arguments are pushed above
//! the frame. A constant of the function's pool is copied into its own slot above the temporaries
//! when the function is entered, so an operand is always a slot: reading one is a plain index. A
//! function that contains a form not covered here (`reset`, `shift`) or takes variadic parameters
//! is printed as closures only (`emit::compile` refuses it), so every program still runs.

mod binary;
mod codec;
mod emit;
mod heap_ops;
mod run;
#[cfg(test)]
mod tests;

pub use binary::{BinArgs, Operator, op};
pub use codec::{decode, encode};
pub use heap_ops::{Hot, heap1, heap2, heap3, heap4, heap_op};
pub use emit::{Links, Lifts, compile};
pub use run::{Frame, Mark, frame_up, run};

use crate::kernel::WordFn;
use crate::repr::word::Boxed;
use crate::residual::row::{BINARY, Binary, HeapRow, QUATERNARY, TERNARY, UNARY};
use crate::term::{Sym, T};

/// A frame slot.
pub type Reg = u16;
/// A slot of the frame. While a function is printed, a constant of its pool is marked by
/// `CONST_BIT` in its operand; `emit::compile` moves each into its slot.
pub type Opnd = u16;
const CONST_BIT: Opnd = 0x8000;

/// One instruction. Jump targets are indices into `Code::ins`; argument lists are ranges
/// `at..at + n` of `Code::args`; a row's index is into `Code::rows`.
#[derive(Clone, Copy)]
#[repr(u8)]
pub enum Ins {
    Mov { dst: Reg, src: Opnd },
    /// An integer or double operation with the row as its fallback, one opcode per operator (see
    /// `bin_ops`).
    Add(BinArgs),
    Sub(BinArgs),
    Mul(BinArgs),
    Lt(BinArgs),
    Le(BinArgs),
    Eq(BinArgs),
    /// A hot heap row, one opcode each (`heap_ops`), on its operands.
    Load(Hot<BINARY>),
    Item(Hot<BINARY>),
    Store(Hot<TERNARY>),
    ListP(Hot<UNARY>),
    IntP(Hot<UNARY>),
    FnP(Hot<UNARY>),
    Len(Hot<UNARY>),
    FnArity(Hot<UNARY>),
    SiteGet(Hot<QUATERNARY>),
    /// The other heap rows, on one, two or three operands (the row's `call`).
    Heap1 { row: HeapRow, dst: Reg, args: [Opnd; 1] },
    Heap2 { row: HeapRow, dst: Reg, args: [Opnd; 2] },
    Heap3 { row: HeapRow, dst: Reg, args: [Opnd; 3] },
    Row { row: u16, at: u32, n: u16, dst: Reg },
    Call { func: u32, at: u32, n: u16, dst: Reg },
    /// A call in tail position: the trampoline makes it after this function returns.
    Tail { func: u32, at: u32, n: u16 },
    /// A closure of residual function `func` over the slots `at..at + n` of the argument table (a
    /// lifted `fn`'s captures; a definition used as a value captures none).
    Closure { func: u32, at: u32, n: u16, dst: Reg },
    /// A call of the closure in slot `callee`, and its tail-position form.
    CallValue { callee: Opnd, at: u32, n: u16, dst: Reg },
    TailValue { callee: Opnd, at: u32, n: u16 },
    Jump { to: u32 },
    /// Jumps when `c` is false.
    Branch { c: Opnd, to: u32 },
    /// Jumps when the binary operation's result is false: a fused compare and branch.
    CmpBranch { op: Binary, row: u16, a: Opnd, b: Opnd, to: u32 },
    Ret { src: Opnd },
    /// Opens a reset in this frame: a mark of the frame, whose value goes to `dst` and resumes at
    /// `to` (the instruction after its `Leave`). The body runs in non-tail position.
    Enter { to: u32, dst: Reg },
    /// Closes the innermost mark of the frame (the body finished normally).
    Leave,
    /// An escape: the value goes to the innermost open mark of the run, its frames are discarded,
    /// and the run resumes there. Without one, the run leaves with `Exit::Abort`.
    Abort { src: Opnd },
}

/// An instruction fits two machine words with room to spare.
const INS_BYTES: usize = 16;
const _: () = assert!(std::mem::size_of::<Ins>() <= INS_BYTES);

/// Where a constant of the pool comes from: a quoted term, or a DSL global by name. Stored code
/// (`codec`) keeps the source, and the words are made from it when the code is restored.
#[derive(Clone, Copy)]
pub enum Konst {
    Term(T),
    Global(Sym),
}

/// A compiled function: its code, the argument operands of its calls, its constant pool (copied
/// into the frame from slot `konst` on entry, each word made from its `sources` entry), the rows
/// it calls (by name, with their word bodies), and its frame's size.
pub struct Code {
    pub ins: Box<[Ins]>,
    pub args: Box<[Opnd]>,
    pub consts: Box<[Boxed]>,
    pub sources: Box<[Konst]>,
    pub konst: Reg,
    pub rows: Box<[(Sym, WordFn)]>,
    pub slots: usize,
}

impl Code {
    /// Whether the code is in range: every slot it names lies in its frame of `slots`, every jump
    /// target is an instruction, and the last instruction ends its path. The loop reads slots and
    /// fetches instructions without bounds checks on this fact (`run::read`, `run::fetch`), so it is
    /// established once where the code is made.
    #[must_use]
    pub fn in_range(&self) -> bool {
        let slot = |r: usize| r < self.slots;
        let targets = self.ins.len();
        let ends = matches!(self.ins.last(), Some(Ins::Ret { .. } | Ins::Tail { .. } | Ins::TailValue { .. } | Ins::Jump { .. }));
        ends && self.args.iter().all(|&a| slot(usize::from(a)))
            && self.ins.iter().all(|ins| {
                written(ins).is_none_or(|d| slot(usize::from(d)))
                    && reads(ins).iter().flatten().all(|&o| slot(usize::from(o)))
                    && target(ins).is_none_or(|t| (t as usize) < targets)
            })
    }
}

impl Code {
    /// The code if it is in range (`in_range`).
    #[must_use]
    pub fn checked(self) -> Option<Code> {
        self.in_range().then_some(self)
    }
}

/// The slot an instruction writes, if it writes one.
#[must_use]
fn written(ins: &Ins) -> Option<Reg> {
    if let Some((_, args)) = ins.as_bin() {
        return Some(args.dst);
    }
    if let Some((_, dst, _)) = ins.heap_call() {
        return Some(dst);
    }
    match *ins {
        Ins::Mov { dst, .. }
        | Ins::Enter { dst, .. }
        | Ins::Row { dst, .. }
        | Ins::Call { dst, .. }
        | Ins::Closure { dst, .. }
        | Ins::CallValue { dst, .. } => Some(dst),
        _ => None,
    }
}

/// The slots an instruction reads (its operands, not its argument table).
#[must_use]
fn reads(ins: &Ins) -> [Option<Opnd>; 3] {
    if let Some((_, args)) = ins.as_bin() {
        return [Some(args.a), Some(args.b), None];
    }
    if let Some((_, _, args)) = ins.heap_call() {
        return std::array::from_fn(|i| args.get(i).copied());
    }
    match *ins {
        Ins::Mov { src: a, .. } | Ins::Ret { src: a } | Ins::Abort { src: a } | Ins::Branch { c: a, .. } => [Some(a), None, None],
        Ins::CmpBranch { a, b, .. } => [Some(a), Some(b), None],
        Ins::CallValue { callee: a, .. } | Ins::TailValue { callee: a, .. } => [Some(a), None, None],
        _ => [None, None, None],
    }
}

/// The instruction a jump-like instruction may continue at.
#[must_use]
fn target(ins: &Ins) -> Option<u32> {
    match *ins {
        Ins::Jump { to } | Ins::Branch { to, .. } | Ins::CmpBranch { to, .. } | Ins::Enter { to, .. } => Some(to),
        _ => None,
    }
}
