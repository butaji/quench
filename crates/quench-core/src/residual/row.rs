//! Printed kernel-row calls. A row's arguments are read as operands (slots and constants in
//! place). The hottest word rows on integers and doubles (`+ - * < <= eq`) first try an inline
//! operation on the words' tags; a word the inline path does not cover calls the row itself, so
//! the result is the row's on every input.

use crate::heap::{FALSE_SYM, Heap, TRUE_SYM};
use crate::kernel::{Fault, WordFn};
use crate::residual::exec::{Args, Flow, Node, Operand, State, push_args};
use crate::repr::word::{Boxed, Shape};
use crate::rows;

/// A binary row's operand count.
const BINARY: usize = 2;

/// A row the printer specializes on its operands.
#[derive(Clone, Copy)]
enum Binary {
    Add,
    Sub,
    Mul,
    Lt,
    Le,
    Eq,
}

fn binary_of(name: &str) -> Option<Binary> {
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
fn on_int(op: Binary, x: i64, y: i64) -> Option<Boxed> {
    match op {
        Binary::Add => Boxed::small_int(x.wrapping_add(y)),
        Binary::Sub => Boxed::small_int(x.wrapping_sub(y)),
        Binary::Mul => Boxed::small_int(x.wrapping_mul(y)),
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
fn binary(op: Binary, x: Boxed, y: Boxed) -> Option<Boxed> {
    if let (Binary::Eq, Some(v)) = (op, equal(x, y)) {
        return Some(v);
    }
    if let (Some(a), Some(b)) = (x.int_value(), y.int_value()) {
        return on_int(op, a, b);
    }
    let (Some(a), Some(b)) = (x.double_value(), y.double_value()) else { return None };
    on_f64(op, a, b)
}

fn binary_node(op: Binary, word: WordFn, a: Operand, b: Operand) -> Node {
    Box::new(move |prog, st, base| {
        let x = a.get(prog, st, base)?;
        let y = b.get(prog, st, base)?;
        match binary(op, x, y) {
            Some(v) => Ok(v),
            None => word(&mut st.heap, &[x, y]).map_err(Flow::Fault),
        }
    })
}

/// Operand counts of the heap rows that get a node of their own.
const UNARY: usize = 1;
const TERNARY: usize = 3;

/// A unary row's node: its operand is read in place, then the row's own body (`f`, the row
/// instantiated for words, so it is called directly and may inline) runs on it.
fn unary<F>(f: F, args: Vec<Operand>) -> Result<Node, Vec<Operand>>
where
    F: Fn(&mut Heap, &[Boxed]) -> Result<Boxed, Fault<Boxed>> + 'static,
{
    let [a] = <[Operand; UNARY]>::try_from(args)?;
    Ok(Box::new(move |prog, st, base| {
        let x = a.get(prog, st, base)?;
        f(&mut st.heap, &[x]).map_err(Flow::Fault)
    }))
}

/// A binary heap row's node (see [`unary`]).
fn binary_direct<F>(f: F, args: Vec<Operand>) -> Result<Node, Vec<Operand>>
where
    F: Fn(&mut Heap, &[Boxed]) -> Result<Boxed, Fault<Boxed>> + 'static,
{
    let [a, b] = <[Operand; BINARY]>::try_from(args)?;
    Ok(Box::new(move |prog, st, base| {
        let (x, y) = (a.get(prog, st, base)?, b.get(prog, st, base)?);
        f(&mut st.heap, &[x, y]).map_err(Flow::Fault)
    }))
}

/// A ternary heap row's node (see [`unary`]).
fn ternary<F>(f: F, args: Vec<Operand>) -> Result<Node, Vec<Operand>>
where
    F: Fn(&mut Heap, &[Boxed]) -> Result<Boxed, Fault<Boxed>> + 'static,
{
    let [a, b, c] = <[Operand; TERNARY]>::try_from(args)?;
    Ok(Box::new(move |prog, st, base| {
        let (x, y, z) = (a.get(prog, st, base)?, b.get(prog, st, base)?, c.get(prog, st, base)?);
        f(&mut st.heap, &[x, y, z]).map_err(Flow::Fault)
    }))
}

/// The dedicated node of a hot heap row, or the arguments back when `name` is not one or the
/// arity differs. Each node calls the row's own generic body at `Heap`, the same function the
/// kernel table's word entry is, so the meaning stays in `rows`.
fn heap_row(name: &str, args: Vec<Operand>) -> Result<Node, Vec<Operand>> {
    match name {
        "list?" => unary(rows::is_list::<Heap>, args),
        "int?" => unary(rows::is_int::<Heap>, args),
        "len" => unary(rows::len::<Heap>, args),
        "item" => binary_direct(rows::item::<Heap>, args),
        "load" => binary_direct(rows::load::<Heap>, args),
        "store!" => ternary(rows::store_cell::<Heap>, args),
        _ => Err(args),
    }
}

/// A row call. When a later argument may call (`rooted`), each earlier value is pushed on the
/// stack, so it is a root while the rest are computed. Otherwise the values stay in Rust: one to
/// `INLINE_ARGS` arguments are read straight into an array.
pub fn row_node(name: &str, word: WordFn, args: Vec<Operand>, rooted: bool) -> Node {
    if rooted {
        return rooted_row(word, args);
    }
    let args = match heap_row(name, args) {
        Ok(node) => return node,
        Err(args) => args,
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
            word(&mut st.heap, &[x]).map_err(Flow::Fault)
        }),
        (Some(a), Some(b), None) => Box::new(move |prog, st, base| {
            let (x, y) = (a.get(prog, st, base)?, b.get(prog, st, base)?);
            word(&mut st.heap, &[x, y]).map_err(Flow::Fault)
        }),
        (Some(a), Some(b), Some(c)) if it.len() == 0 => Box::new(move |prog, st, base| {
            let (x, y, z) = (a.get(prog, st, base)?, b.get(prog, st, base)?, c.get(prog, st, base)?);
            word(&mut st.heap, &[x, y, z]).map_err(Flow::Fault)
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
        word(&mut st.heap, &values).map_err(Flow::Fault)
    })
}

fn call_row(word: WordFn, st: &mut State, start: usize) -> Result<Boxed, Flow> {
    let State { heap, stack, .. } = st;
    word(heap, &stack[start..]).map_err(Flow::Fault)
}
