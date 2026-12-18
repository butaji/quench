//! Register code as words, for the boot image. A constant is kept as its source (a quoted term or
//! a DSL global) and a row as its name, so the words mean the same in any machine booted from the
//! same DSL: `decode` makes the constant words and the row bodies again, in the machine it is given.
//!
//! Layout: the frame's slots, the constant base, the instructions (each `INS_WORDS` words: a tag and
//! its fields), the argument operands, the constant sources (a kind and an id), the row names.

use super::{BinArgs, Code, Ins, Konst, Opnd, Reg, heap1, heap2, heap3, heap4};
use crate::heap::Heap;
use crate::kernel;
use crate::repr::word::Boxed;
use crate::residual::row::{BINARY, Binary, HeapRow, TERNARY, UNARY, heap_row_of_word};
use crate::term::{Store, Sym, T};

const INS_WORDS: usize = 6;
const SOURCE_TERM: u32 = 0;
const SOURCE_GLOBAL: u32 = 1;

const T_MOV: u32 = 0;
const T_BIN: u32 = 1;
const T_HEAP1: u32 = 2;
const T_HEAP2: u32 = 3;
const T_HEAP3: u32 = 4;
const T_ROW: u32 = 5;
const T_CALL: u32 = 6;
const T_TAIL: u32 = 7;
const T_JUMP: u32 = 8;
const T_BRANCH: u32 = 9;
const T_CMP: u32 = 10;
const T_RET: u32 = 11;
const T_CALL_VALUE: u32 = 12;
const T_TAIL_VALUE: u32 = 13;
const T_CLOSURE: u32 = 14;
const T_ENTER: u32 = 15;
const T_LEAVE: u32 = 16;
const T_ABORT: u32 = 17;
const T_SITE: u32 = 18;

/// The code's words (see the module's layout).
#[must_use]
pub fn encode(code: &Code) -> Vec<u32> {
    let mut out = vec![u32::from(code.konst), code.slots as u32, code.ins.len() as u32];
    out.extend(code.ins.iter().flat_map(|&i| ins_words(i)));
    out.push(code.args.len() as u32);
    out.extend(code.args.iter().map(|&a| u32::from(a)));
    out.push(code.sources.len() as u32);
    for &src in code.sources.iter() {
        match src {
            Konst::Term(t) => out.extend([SOURCE_TERM, t.0]),
            Konst::Global(s) => out.extend([SOURCE_GLOBAL, s.0]),
        }
    }
    out.push(code.rows.len() as u32);
    out.extend(code.rows.iter().map(|&(s, _)| s.0));
    out
}

/// The code of `words`, with its constants made in `heap` (each pushed to `constants`, the roots)
/// and its rows looked up by name in `store`. `None` when the words are not a code of this layout.
pub fn decode(words: &[u32], store: &Store, heap: &mut Heap, constants: &mut Vec<Boxed>) -> Option<Code> {
    let mut r = Reader { words, at: 0 };
    let konst = Reg::try_from(r.next()?).ok()?;
    let slots = r.next()? as usize;
    let ins = (0..r.next()?).map(|_| ins_of(r.take(INS_WORDS)?)).collect::<Option<Box<[Ins]>>>()?;
    let args = (0..r.next()?).map(|_| Opnd::try_from(r.next()?).ok()).collect::<Option<Box<[Opnd]>>>()?;
    let sources = (0..r.next()?).map(|_| source_of(&mut r)).collect::<Option<Box<[Konst]>>>()?;
    let consts = sources.iter().map(|&src| make_const(src, store, heap, constants)).collect::<Option<Box<[Boxed]>>>()?;
    let rows = (0..r.next()?).map(|_| row_of(store, Sym(r.next()?))).collect::<Option<Box<[_]>>>()?;
    (r.at == words.len()).then(|| Code { ins, args, consts, sources, konst, rows, slots }.checked()).flatten()
}

fn make_const(src: Konst, store: &Store, heap: &mut Heap, constants: &mut Vec<Boxed>) -> Option<Boxed> {
    let v = match src {
        Konst::Term(t) => heap.from_term(store, t),
        Konst::Global(s) => heap.global_named(store.name(s))?,
    };
    constants.push(v);
    Some(v)
}

fn row_of(store: &Store, s: Sym) -> Option<(Sym, kernel::WordFn)> {
    let word = kernel::lookup_name(store.name(s)).and_then(|p| p.word)?;
    Some((s, word))
}

fn source_of(r: &mut Reader) -> Option<Konst> {
    let (kind, id) = (r.next()?, r.next()?);
    match kind {
        SOURCE_TERM => Some(Konst::Term(T(id))),
        SOURCE_GLOBAL => Some(Konst::Global(Sym(id))),
        _ => None,
    }
}

/// A cursor over the words of a code.
struct Reader<'a> {
    words: &'a [u32],
    at: usize,
}

impl<'a> Reader<'a> {
    fn next(&mut self) -> Option<u32> {
        let w = *self.words.get(self.at)?;
        self.at += 1;
        Some(w)
    }

    fn take(&mut self, n: usize) -> Option<&'a [u32]> {
        let s = self.words.get(self.at..self.at + n)?;
        self.at += n;
        Some(s)
    }
}

fn reg(w: u32) -> Option<Reg> {
    Reg::try_from(w).ok()
}

fn binary_word(op: Binary) -> u32 {
    match op {
        Binary::Add => 0,
        Binary::Sub => 1,
        Binary::Mul => 2,
        Binary::Lt => 3,
        Binary::Le => 4,
        Binary::Eq => 5,
    }
}

fn binary_of_word(w: u32) -> Option<Binary> {
    Some(match w {
        0 => Binary::Add,
        1 => Binary::Sub,
        2 => Binary::Mul,
        3 => Binary::Lt,
        4 => Binary::Le,
        5 => Binary::Eq,
        _ => return None,
    })
}

/// A heap row's tag and fields: a four-operand row (`site-get`) carries its row in its tag.
fn heap_words(row: HeapRow, dst: Reg, args: &[Opnd]) -> [u32; INS_WORDS] {
    if let (HeapRow::SiteGet, &[a, b, c, d]) = (row, args) {
        return [T_SITE, u32::from(dst), u32::from(a), u32::from(b), u32::from(c), u32::from(d)];
    }
    let tag = match args.len() {
        UNARY => T_HEAP1,
        BINARY => T_HEAP2,
        _ => T_HEAP3,
    };
    let [a, b, c]: [u32; TERNARY] = std::array::from_fn(|i| args.get(i).map_or_else(Default::default, |&o| u32::from(o)));
    [tag, row as u32, u32::from(dst), a, b, c]
}

/// An instruction as its tag and fields, padded to `INS_WORDS`.
fn ins_words(ins: Ins) -> [u32; INS_WORDS] {
    if let Some((row, dst, args)) = ins.heap_call() {
        return heap_words(row, dst, args);
    }
    if let Some((op, args)) = ins.as_bin() {
        let r = u32::from;
        return [T_BIN, binary_word(op), r(args.row), r(args.dst), r(args.a), r(args.b)];
    }
    match ins {
        Ins::Jump { .. } | Ins::Branch { .. } | Ins::CmpBranch { .. } | Ins::Enter { .. } => flow_words(ins),
        Ins::CallValue { callee, at, n, dst } => [T_CALL_VALUE, u32::from(callee), at, u32::from(n), u32::from(dst), 0],
        Ins::TailValue { callee, at, n } => [T_TAIL_VALUE, u32::from(callee), at, u32::from(n), 0, 0],
        Ins::Closure { func, at, n, dst } => [T_CLOSURE, func, at, u32::from(n), u32::from(dst), 0],
        Ins::Leave | Ins::Abort { .. } => escape_words(ins),
        _ => value_words(ins),
    }
}

/// The words of an escape's instructions (`Leave`, `Abort`).
fn escape_words(ins: Ins) -> [u32; INS_WORDS] {
    match ins {
        Ins::Leave => [T_LEAVE, 0, 0, 0, 0, 0],
        Ins::Abort { src } => [T_ABORT, u32::from(src), 0, 0, 0, 0],
        _ => unreachable!("escape_words takes an escape"),
    }
}

/// The words of an instruction that computes a value (moves, operations, calls, returns).
fn value_words(ins: Ins) -> [u32; INS_WORDS] {
    let r = u32::from;
    match ins {
        Ins::Mov { dst, src } => [T_MOV, r(dst), r(src), 0, 0, 0],
        Ins::Row { row, at, n, dst } => [T_ROW, r(row), at, r(n), r(dst), 0],
        Ins::Call { func, at, n, dst } => [T_CALL, func, at, r(n), r(dst), 0],
        Ins::Tail { func, at, n } => [T_TAIL, func, at, r(n), 0, 0],
        Ins::Ret { src } => [T_RET, r(src), 0, 0, 0, 0],
        _ => flow_words(ins),
    }
}

/// The words of a jump or a branch (`flow_words` takes the jumps and branches only).
fn flow_words(ins: Ins) -> [u32; INS_WORDS] {
    let r = u32::from;
    match ins {
        Ins::Jump { to } => [T_JUMP, to, 0, 0, 0, 0],
        Ins::Branch { c, to } => [T_BRANCH, r(c), to, 0, 0, 0],
        Ins::CmpBranch { op, row, a, b, to } => [T_CMP, binary_word(op), r(row), r(a), r(b), to],
        Ins::Enter { to, dst } => [T_ENTER, to, r(dst), 0, 0, 0],
        _ => value_words(ins),
    }
}

/// The instruction of its words; `None` for a tag or a field out of range.
fn ins_of(w: &[u32]) -> Option<Ins> {
    let [tag, ..] = *w else { return None };
    match tag {
        T_JUMP | T_BRANCH | T_CMP | T_ENTER => flow_of(w),
        T_CALL_VALUE | T_TAIL_VALUE => value_call_of(w),
        T_CLOSURE => closure_of(w),
        T_LEAVE | T_ABORT => escape_of(w),
        _ => value_of(w),
    }
}

fn escape_of(w: &[u32]) -> Option<Ins> {
    let [tag, a, ..] = *w else { return None };
    Some(match tag {
        T_LEAVE => Ins::Leave,
        T_ABORT => Ins::Abort { src: reg(a)? },
        _ => return None,
    })
}

fn closure_of(w: &[u32]) -> Option<Ins> {
    let [_, func, at, n, dst, _] = *w else { return None };
    Some(Ins::Closure { func, at, n: u16::try_from(n).ok()?, dst: reg(dst)? })
}

/// A heap instruction from its tag and fields (see `heap_words`).
fn heap_of(tag: u32, w: &[u32]) -> Option<Ins> {
    let [_, a, b, c, d, e] = *w else { return None };
    Some(match tag {
        T_HEAP1 => heap1(heap_row_of_word(a)?, reg(b)?, reg(c)?),
        T_HEAP2 => heap2(heap_row_of_word(a)?, reg(b)?, reg(c)?, reg(d)?),
        T_HEAP3 => heap3(heap_row_of_word(a)?, reg(b)?, reg(c)?, reg(d)?, reg(e)?),
        T_SITE => heap4(HeapRow::SiteGet, reg(a)?, [reg(b)?, reg(c)?, reg(d)?, reg(e)?])?,
        _ => return None,
    })
}

fn value_of(w: &[u32]) -> Option<Ins> {
    let [tag, a, b, c, d, e] = *w else { return None };
    let small = |x: u32| u16::try_from(x).ok();
    Some(match tag {
        T_MOV => Ins::Mov { dst: reg(a)?, src: reg(b)? },
        T_BIN => Ins::bin(binary_of_word(a)?, BinArgs { row: small(b)?, dst: reg(c)?, a: reg(d)?, b: reg(e)? }),
        T_HEAP1 | T_HEAP2 | T_HEAP3 | T_SITE => heap_of(tag, w)?,
        T_ROW => Ins::Row { row: small(a)?, at: b, n: small(c)?, dst: reg(d)? },
        T_CALL => Ins::Call { func: a, at: b, n: small(c)?, dst: reg(d)? },
        T_TAIL => Ins::Tail { func: a, at: b, n: small(c)? },
        T_RET => Ins::Ret { src: reg(a)? },
        _ => return None,
    })
}

fn value_call_of(w: &[u32]) -> Option<Ins> {
    let [tag, a, b, c, d, _] = *w else { return None };
    let n = u16::try_from(c).ok()?;
    Some(match tag {
        T_CALL_VALUE => Ins::CallValue { callee: reg(a)?, at: b, n, dst: reg(d)? },
        T_TAIL_VALUE => Ins::TailValue { callee: reg(a)?, at: b, n },
        _ => return None,
    })
}

fn flow_of(w: &[u32]) -> Option<Ins> {
    let [tag, a, b, c, d, e] = *w else { return None };
    let small = |x: u32| u16::try_from(x).ok();
    Some(match tag {
        T_JUMP => Ins::Jump { to: a },
        T_BRANCH => Ins::Branch { c: reg(a)?, to: b },
        T_CMP => Ins::CmpBranch { op: binary_of_word(a)?, row: small(b)?, a: reg(c)?, b: reg(d)?, to: e },
        T_ENTER => Ins::Enter { to: a, dst: reg(b)? },
        _ => return None,
    })
}
