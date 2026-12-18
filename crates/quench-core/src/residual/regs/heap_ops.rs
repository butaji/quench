//! The heap instructions of register code. A hot heap row has its own opcode (`Ins::Load`,
//! `Ins::Item`, ...), so the loop dispatches on the row once and its operands have their arity in
//! the type (`Hot<N>`). The row's hot path runs on them, and its generic body is the cold path. The
//! other heap rows keep the generic opcodes (`Ins::Heap1..3`), which run the row's `call`.

use super::{Ins, Opnd, Reg};
use crate::domain::{Domain, Outcome};
use crate::heap::Heap;
use crate::repr::word::{Boxed, Shape};
use crate::residual::exec::{Flow, fault};
use crate::residual::row::{BINARY, HeapRow, QUATERNARY, TERNARY, UNARY};
use crate::rows;

/// The operands of a hot heap row's opcode: the destination and the `N` operands.
#[derive(Clone, Copy)]
pub struct Hot<const N: usize> {
    pub dst: Reg,
    pub args: [Opnd; N],
}

/// A hot heap row as an opcode: its hot path on the operands (`None` for other operands) and its
/// generic body, which answers every other case.
pub trait HeapOp<const N: usize> {
    fn hot(heap: &mut Heap, args: [Boxed; N]) -> Option<Boxed>;
    fn cold(heap: &mut Heap, args: [Boxed; N]) -> Outcome<Boxed>;
}

/// The opcode's row runs on the values of its operands and stores its result.
#[inline(always)]
fn typed<const N: usize, O: HeapOp<N>>(heap: &mut Heap, h: Hot<N>, get: impl Fn(Opnd) -> Boxed) -> Result<(Reg, Boxed), Flow> {
    let args = h.args.map(get);
    let v = match O::hot(heap, args) {
        Some(v) => v,
        None => O::cold(heap, args).map_err(fault)?,
    };
    Ok((h.dst, v))
}

/// The heap instruction of `ins`, run in the frame at `base`: a hot row's opcode, else the generic one.
#[inline(always)]
pub fn heap_ins(heap: &mut Heap, ins: Ins, get: impl Fn(Opnd) -> Boxed) -> Result<(Reg, Boxed), Flow> {
    match ins {
        Ins::Load(h) => typed::<BINARY, Load>(heap, h, get),
        Ins::Item(h) => typed::<BINARY, Item>(heap, h, get),
        Ins::Store(h) => typed::<TERNARY, Store>(heap, h, get),
        Ins::ListP(h) => typed::<UNARY, ListP>(heap, h, get),
        Ins::IntP(h) => typed::<UNARY, IntP>(heap, h, get),
        Ins::FnP(h) => typed::<UNARY, FnP>(heap, h, get),
        Ins::Len(h) => typed::<UNARY, Len>(heap, h, get),
        Ins::FnArity(h) => typed::<UNARY, FnArity>(heap, h, get),
        Ins::SiteGet(h) => typed::<QUATERNARY, SiteGet>(heap, h, get),
        _ => generic_ins(heap, ins, get),
    }
}

/// The generic heap opcodes: the row's `call` on its operand values.
#[inline(never)]
fn generic_ins(heap: &mut Heap, ins: Ins, get: impl Fn(Opnd) -> Boxed) -> Result<(Reg, Boxed), Flow> {
    let (row, dst, args) = ins.heap_call().expect("generic_ins takes a generic heap instruction");
    let mut vals = [Boxed::NIL; TERNARY];
    for (v, &a) in vals.iter_mut().zip(args) {
        *v = get(a);
    }
    let v = row.call(heap, &vals[..args.len()]).map_err(fault)?;
    Ok((dst, v))
}

/// `load`: a cell's element by index.
pub struct Load;
impl HeapOp<BINARY> for Load {
    fn hot(heap: &mut Heap, [cell, i]: [Boxed; BINARY]) -> Option<Boxed> {
        heap.load_hot(cell, i)
    }
    fn cold(heap: &mut Heap, [cell, i]: [Boxed; BINARY]) -> Outcome<Boxed> {
        rows::load(heap, &[cell, i])
    }
}

/// `item`: a list's element by index.
pub struct Item;
impl HeapOp<BINARY> for Item {
    fn hot(heap: &mut Heap, [list, i]: [Boxed; BINARY]) -> Option<Boxed> {
        heap.item_hot(list, i)
    }
    fn cold(heap: &mut Heap, [list, i]: [Boxed; BINARY]) -> Outcome<Boxed> {
        rows::item(heap, &[list, i])
    }
}

/// `store!`: stores into a cell, and yields the stored value.
pub struct Store;
impl HeapOp<TERNARY> for Store {
    fn hot(heap: &mut Heap, [cell, i, v]: [Boxed; TERNARY]) -> Option<Boxed> {
        heap.store_hot(cell, i, v).map(|()| v)
    }
    fn cold(heap: &mut Heap, [cell, i, v]: [Boxed; TERNARY]) -> Outcome<Boxed> {
        rows::store_cell(heap, &[cell, i, v])
    }
}

/// `list?`: nil, or a list (decided on the word, `Heap::is_list_hot`).
pub struct ListP;
impl HeapOp<UNARY> for ListP {
    fn hot(heap: &mut Heap, [v]: [Boxed; UNARY]) -> Option<Boxed> {
        Some(heap.truth(heap.is_list_hot(v)))
    }
    fn cold(heap: &mut Heap, [v]: [Boxed; UNARY]) -> Outcome<Boxed> {
        rows::is_list(heap, &[v])
    }
}

/// `int?`: an immediate integer is one, every other value is decided by the generic body.
pub struct IntP;
impl HeapOp<UNARY> for IntP {
    fn hot(heap: &mut Heap, [v]: [Boxed; UNARY]) -> Option<Boxed> {
        v.int_value().map(|_| heap.truth(true))
    }
    fn cold(heap: &mut Heap, [v]: [Boxed; UNARY]) -> Outcome<Boxed> {
        rows::is_int(heap, &[v])
    }
}

/// `fn?`: a closure word is one, every other value is decided by the generic body.
pub struct FnP;
impl HeapOp<UNARY> for FnP {
    fn hot(heap: &mut Heap, [v]: [Boxed; UNARY]) -> Option<Boxed> {
        matches!(v.shape(), Shape::Func(_)).then(|| heap.truth(true))
    }
    fn cold(heap: &mut Heap, [v]: [Boxed; UNARY]) -> Outcome<Boxed> {
        rows::is_fn(heap, &[v])
    }
}

/// `len`: the length of a list (no hot path: the generic body).
pub struct Len;
impl HeapOp<UNARY> for Len {
    fn hot(_: &mut Heap, _: [Boxed; UNARY]) -> Option<Boxed> {
        None
    }
    fn cold(heap: &mut Heap, [v]: [Boxed; UNARY]) -> Outcome<Boxed> {
        rows::len(heap, &[v])
    }
}

/// `fn-arity`: the parameter count of a function value (no hot path: the generic body).
pub struct FnArity;
impl HeapOp<UNARY> for FnArity {
    fn hot(_: &mut Heap, _: [Boxed; UNARY]) -> Option<Boxed> {
        None
    }
    fn cold(heap: &mut Heap, [v]: [Boxed; UNARY]) -> Outcome<Boxed> {
        rows::fn_arity(heap, &[v])
    }
}

/// `site-get`: a field site's cached element (`rows::site_get`). Its hot path misses only on a
/// guard mismatch, which reads nil; the generic body answers the operands it cannot decode, also
/// as nil, since a miss is always answered by the caller's slow path.
pub struct SiteGet;
impl HeapOp<QUATERNARY> for SiteGet {
    fn hot(heap: &mut Heap, [header, cache, entry, layout]: [Boxed; QUATERNARY]) -> Option<Boxed> {
        heap.site_get_hot(header, cache, entry, layout)
    }
    fn cold(heap: &mut Heap, args: [Boxed; QUATERNARY]) -> Outcome<Boxed> {
        rows::site_get(heap, &args)
    }
}

/// The instruction of a one-operand heap row: its own opcode when it is a hot row, else the generic.
#[must_use]
pub fn heap1(row: HeapRow, dst: Reg, a: Opnd) -> Ins {
    let args = [a];
    match row {
        HeapRow::IsList => Ins::ListP(Hot { dst, args }),
        HeapRow::IsInt => Ins::IntP(Hot { dst, args }),
        HeapRow::IsFn => Ins::FnP(Hot { dst, args }),
        HeapRow::Len => Ins::Len(Hot { dst, args }),
        HeapRow::FnArity => Ins::FnArity(Hot { dst, args }),
        _ => Ins::Heap1 { row, dst, args },
    }
}

/// The instruction of a two-operand heap row (see `heap1`).
#[must_use]
pub fn heap2(row: HeapRow, dst: Reg, a: Opnd, b: Opnd) -> Ins {
    let args = [a, b];
    match row {
        HeapRow::Load => Ins::Load(Hot { dst, args }),
        HeapRow::Item => Ins::Item(Hot { dst, args }),
        _ => Ins::Heap2 { row, dst, args },
    }
}

/// The instruction of a three-operand heap row (see `heap1`).
#[must_use]
pub fn heap3(row: HeapRow, dst: Reg, a: Opnd, b: Opnd, c: Opnd) -> Ins {
    let args = [a, b, c];
    match row {
        HeapRow::StoreCell => Ins::Store(Hot { dst, args }),
        _ => Ins::Heap3 { row, dst, args },
    }
}

/// The instruction of a four-operand heap row: `site-get`'s opcode, and no other row has four.
#[must_use]
pub fn heap4(row: HeapRow, dst: Reg, args: [Opnd; QUATERNARY]) -> Option<Ins> {
    match row {
        HeapRow::SiteGet => Some(Ins::SiteGet(Hot { dst, args })),
        _ => None,
    }
}

/// The heap instruction of row `row` on `ops`, of the row's arity; `None` for any other arity.
#[must_use]
pub fn heap_op(row: HeapRow, dst: Reg, ops: &[Opnd]) -> Option<Ins> {
    Some(match *ops {
        [a] => heap1(row, dst, a),
        [a, b] => heap2(row, dst, a, b),
        [a, b, c] => heap3(row, dst, a, b, c),
        [a, b, c, d] => return heap4(row, dst, [a, b, c, d]),
        _ => return None,
    })
}

impl Ins {
    /// The row, destination and operands of a heap instruction.
    #[must_use]
    #[inline]
    pub fn heap_call(&self) -> Option<(HeapRow, Reg, &[Opnd])> {
        match self {
            Ins::Heap1 { row, dst, args } => Some((*row, *dst, &args[..])),
            Ins::Heap2 { row, dst, args } => Some((*row, *dst, &args[..])),
            Ins::Heap3 { row, dst, args } => Some((*row, *dst, &args[..])),
            _ => self.typed_call(),
        }
    }

    #[inline]
    fn typed_call(&self) -> Option<(HeapRow, Reg, &[Opnd])> {
        Some(match self {
            Ins::Load(h) => (HeapRow::Load, h.dst, &h.args[..]),
            Ins::Item(h) => (HeapRow::Item, h.dst, &h.args[..]),
            Ins::Store(h) => (HeapRow::StoreCell, h.dst, &h.args[..]),
            Ins::ListP(h) => (HeapRow::IsList, h.dst, &h.args[..]),
            Ins::IntP(h) => (HeapRow::IsInt, h.dst, &h.args[..]),
            Ins::FnP(h) => (HeapRow::IsFn, h.dst, &h.args[..]),
            Ins::Len(h) => (HeapRow::Len, h.dst, &h.args[..]),
            Ins::FnArity(h) => (HeapRow::FnArity, h.dst, &h.args[..]),
            Ins::SiteGet(h) => (HeapRow::SiteGet, h.dst, &h.args[..]),
            _ => return None,
        })
    }

    /// The operands of a heap instruction, rewritten in place (`Code::in_range`'s rebasing).
    #[inline]
    pub fn heap_args_mut(&mut self) -> Option<&mut [Opnd]> {
        match self {
            Ins::Heap1 { args, .. } => Some(&mut args[..]),
            Ins::Heap2 { args, .. } => Some(&mut args[..]),
            Ins::Heap3 { args, .. } => Some(&mut args[..]),
            _ => self.typed_args_mut(),
        }
    }

    #[inline]
    fn typed_args_mut(&mut self) -> Option<&mut [Opnd]> {
        Some(match self {
            Ins::Load(h) => &mut h.args[..],
            Ins::Item(h) => &mut h.args[..],
            Ins::Store(h) => &mut h.args[..],
            Ins::ListP(h) => &mut h.args[..],
            Ins::IntP(h) => &mut h.args[..],
            Ins::FnP(h) => &mut h.args[..],
            Ins::Len(h) => &mut h.args[..],
            Ins::FnArity(h) => &mut h.args[..],
            Ins::SiteGet(h) => &mut h.args[..],
            _ => return None,
        })
    }
}
