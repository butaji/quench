//! Printed kernel-row calls. A row's arguments are read as operands (slots and constants in
//! place). The hottest word rows on integers and doubles (`+ - * < <= eq`) first try an inline
//! operation on the words' tags; a word the inline path does not cover calls the row itself, so
//! the result is the row's on every input.

use crate::heap::{FALSE_SYM, Heap, TRUE_SYM};
use crate::kernel::{Fault, WordFn};
use crate::residual::exec::{Args, Flow, Node, Operand, State, fault, push_args};
use crate::repr::word::{Boxed, Shape};
use crate::rows;

/// A binary row's operand count.
pub const BINARY: usize = 2;

/// A row the printer specializes on its operands.
#[derive(Clone, Copy)]
pub enum Binary {
    Add,
    Sub,
    Mul,
    Lt,
    Le,
    Eq,
}

pub fn binary_of(name: &str) -> Option<Binary> {
    Some(match name {
        "+" => Binary::Add,
        "-" => Binary::Sub,
        "*" => Binary::Mul,
        "<" => Binary::Lt,
        "<=" => Binary::Le,
        "eq" => Binary::Eq,
        _ => return None,
    })
}

fn truth(b: bool) -> Boxed {
    Boxed::sym(if b { TRUE_SYM } else { FALSE_SYM })
}

/// The integer result of `op` on two integers; `None` when the result needs a big-integer box.
#[inline(always)]
fn on_int(op: Binary, x: i64, y: i64) -> Option<Boxed> {
    match op {
        Binary::Add => Boxed::int_word(x.wrapping_add(y)),
        Binary::Sub => Boxed::int_word(x.wrapping_sub(y)),
        Binary::Mul => Boxed::int_word(x.wrapping_mul(y)),
        Binary::Lt => Some(truth(x < y)),
        Binary::Le => Some(truth(x <= y)),
        Binary::Eq => Some(truth(x == y)),
    }
}

/// The double result of `op`; `None` for an unordered comparison (the row faults) and for `eq`
/// (the row's structural equality).
fn on_f64(op: Binary, x: f64, y: f64) -> Option<Boxed> {
    match op {
        Binary::Add => Some(Boxed::double(x + y)),
        Binary::Sub => Some(Boxed::double(x - y)),
        Binary::Mul => Some(Boxed::double(x * y)),
        Binary::Lt => x.partial_cmp(&y).map(|o| truth(o.is_lt())),
        Binary::Le => x.partial_cmp(&y).map(|o| truth(o.is_le())),
        Binary::Eq => None,
    }
}

/// Whether `v` is a word that equals only itself: nil, a string, a symbol or a boolean (strings
/// and symbols are interned, so equal ones have one word).
fn is_atom(v: Boxed) -> bool {
    matches!(v.shape(), Shape::Nil | Shape::Str(_) | Shape::Sym(_) | Shape::Bool(_))
}

/// `eq` when the words decide it: identical words, or an atom against a different word. Any
/// other pair (integers, tuples, cells, doubles) is left to the numeric rule or the row.
fn equal(x: Boxed, y: Boxed) -> Option<Boxed> {
    (x == y || is_atom(x) || is_atom(y)).then(|| truth(x == y))
}

/// `op` on two words when both are integers, or both doubles; `None` leaves it to the row.
#[inline]
pub fn binary(op: Binary, x: Boxed, y: Boxed) -> Option<Boxed> {
    if let (Binary::Eq, Some(v)) = (op, equal(x, y)) {
        return Some(v);
    }
    if let (Some(a), Some(b)) = (x.int_value(), y.int_value()) {
        return on_int(op, a, b);
    }
    let (Some(a), Some(b)) = (x.double_value(), y.double_value()) else { return None };
    on_f64(op, a, b)
}

/// The inline path of a binary operation: integers (one tag test on both operands) or doubles, and
/// `None` for every other pair, which `binary` and then the row decide.
#[inline(always)]
pub fn binary_inline(op: Binary, x: Boxed, y: Boxed) -> Option<Boxed> {
    if let Some((a, b)) = Boxed::int_pair(x, y) {
        return on_int(op, a, b);
    }
    if let Binary::Eq = op {
        return equal(x, y);
    }
    let (Some(a), Some(b)) = (x.double_value(), y.double_value()) else { return None };
    on_f64(op, a, b)
}

/// The truth of a comparison fused into a branch, on two integers or two doubles. `None` is any
/// other pair or operation, and an unordered double comparison, which the general path decides.
#[inline(always)]
pub fn test_inline(op: Binary, x: Boxed, y: Boxed) -> Option<bool> {
    if let Some((a, b)) = Boxed::int_pair(x, y) {
        return match op {
            Binary::Lt => Some(a < b),
            Binary::Le => Some(a <= b),
            Binary::Eq => Some(a == b),
            _ => None,
        };
    }
    let (Some(a), Some(b)) = (x.double_value(), y.double_value()) else { return None };
    match op {
        Binary::Lt => a.partial_cmp(&b).map(|o| o.is_lt()),
        Binary::Le => a.partial_cmp(&b).map(|o| o.is_le()),
        _ => None,
    }
}

fn binary_node(op: Binary, word: WordFn, a: Operand, b: Operand) -> Node {
    Box::new(move |prog, st, base| {
        let x = a.get(prog, st, base)?;
        let y = b.get(prog, st, base)?;
        match binary(op, x, y) {
            Some(v) => Ok(v),
            None => word(&mut st.heap, &[x, y]).map_err(fault),
        }
    })
}

/// Operand counts of the heap rows that get a node of their own, and of the binary rows.
pub const UNARY: usize = 1;
pub const TERNARY: usize = 3;

/// A hot heap row the printers call directly: the closure printer's node and the register
/// code's instruction both run it. Its meaning is the row's own generic body at `Heap`.
#[derive(Clone, Copy)]
pub enum HeapRow {
    IsList,
    IsInt,
    Len,
    Item,
    Load,
    StoreCell,
}

/// The hot heap row `name` when it takes `arity` operands; the printers share this selection.
#[must_use]
pub fn heap_row_of(name: &str, arity: usize) -> Option<HeapRow> {
    let (row, n) = match name {
        "list?" => (HeapRow::IsList, UNARY),
        "int?" => (HeapRow::IsInt, UNARY),
        "len" => (HeapRow::Len, UNARY),
        "item" => (HeapRow::Item, BINARY),
        "load" => (HeapRow::Load, BINARY),
        "store!" => (HeapRow::StoreCell, TERNARY),
        _ => return None,
    };
    (n == arity).then_some(row)
}

impl HeapRow {
    /// The row's result on `args` (of the row's arity).
    #[inline]
    pub fn call(self, heap: &mut Heap, args: &[Boxed]) -> Result<Boxed, Fault<Boxed>> {
        match self {
            Self::IsList => rows::is_list::<Heap>(heap, args),
            Self::IsInt => rows::is_int::<Heap>(heap, args),
            Self::Len => rows::len::<Heap>(heap, args),
            Self::Item => match heap.item_hot(args[0], args[1]) {
                Some(v) => Ok(v),
                None => rows::item::<Heap>(heap, args),
            },
            Self::Load => match heap.load_hot(args[0], args[1]) {
                Some(v) => Ok(v),
                None => rows::load::<Heap>(heap, args),
            },
            Self::StoreCell => match heap.store_hot(args[0], args[1], args[2]) {
                Some(()) => Ok(args[2]),
                None => rows::store_cell::<Heap>(heap, args),
            },
        }
    }
}

/// The node of a hot heap row: its operands are read in place, then the row runs on them.
fn heap_node(row: HeapRow, args: Vec<Operand>) -> Result<Node, Vec<Operand>> {
    match args.len() {
        UNARY => {
            let [a] = <[Operand; UNARY]>::try_from(args)?;
            Ok(Box::new(move |prog, st, base| {
                let x = a.get(prog, st, base)?;
                row.call(&mut st.heap, &[x]).map_err(fault)
            }))
        }
        BINARY => {
            let [a, b] = <[Operand; BINARY]>::try_from(args)?;
            Ok(Box::new(move |prog, st, base| {
                let (x, y) = (a.get(prog, st, base)?, b.get(prog, st, base)?);
                row.call(&mut st.heap, &[x, y]).map_err(fault)
            }))
        }
        _ => {
            let [a, b, c] = <[Operand; TERNARY]>::try_from(args)?;
            Ok(Box::new(move |prog, st, base| {
                let (x, y, z) = (a.get(prog, st, base)?, b.get(prog, st, base)?, c.get(prog, st, base)?);
                row.call(&mut st.heap, &[x, y, z]).map_err(fault)
            }))
        }
    }
}

/// A row call. When a later argument may call (`rooted`), each earlier value is pushed on the
/// stack, so it is a root while the rest are computed. Otherwise the values stay in Rust: one to
/// `INLINE_ARGS` arguments are read straight into an array.
pub fn row_node(name: &str, word: WordFn, args: Vec<Operand>, rooted: bool) -> Node {
    if rooted {
        return rooted_row(word, args);
    }
    let args = match heap_row_of(name, args.len()) {
        Some(row) => match heap_node(row, args) {
            Ok(node) => return node,
            Err(args) => args,
        },
        None => args,
    };
    match (binary_of(name), <[Operand; BINARY]>::try_from(args)) {
        (Some(op), Ok([a, b])) => binary_node(op, word, a, b),
        (_, Ok(pair)) => plain_row(word, pair.into()),
        (_, Err(args)) => plain_row(word, args),
    }
}

fn rooted_row(word: WordFn, args: Vec<Operand>) -> Node {
    Box::new(move |prog, st, base| {
        let start = push_args(prog, st, base, &args)?;
        let result = call_row(word, st, start);
        st.stack.truncate(start);
        result
    })
}

fn plain_row(word: WordFn, args: Vec<Operand>) -> Node {
    let mut it = args.into_iter();
    match (it.next(), it.next(), it.next()) {
        (Some(a), None, _) => Box::new(move |prog, st, base| {
            let x = a.get(prog, st, base)?;
            word(&mut st.heap, &[x]).map_err(fault)
        }),
        (Some(a), Some(b), None) => Box::new(move |prog, st, base| {
            let (x, y) = (a.get(prog, st, base)?, b.get(prog, st, base)?);
            word(&mut st.heap, &[x, y]).map_err(fault)
        }),
        (Some(a), Some(b), Some(c)) if it.len() == 0 => Box::new(move |prog, st, base| {
            let (x, y, z) = (a.get(prog, st, base)?, b.get(prog, st, base)?, c.get(prog, st, base)?);
            word(&mut st.heap, &[x, y, z]).map_err(fault)
        }),
        (first, second, third) => {
            let args: Vec<Operand> = [first, second, third].into_iter().flatten().chain(it).collect();
            many_row(word, args)
        }
    }
}

fn many_row(word: WordFn, args: Vec<Operand>) -> Node {
    Box::new(move |prog, st, base| {
        let mut values = Args::new();
        for a in &args {
            values.push(a.get(prog, st, base)?);
        }
        word(&mut st.heap, &values).map_err(fault)
    })
}

fn call_row(word: WordFn, st: &mut State, start: usize) -> Result<Boxed, Flow> {
    let State { heap, stack, .. } = st;
    word(heap, &stack[start..]).map_err(fault)
}
