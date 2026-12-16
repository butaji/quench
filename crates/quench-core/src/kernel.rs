//! The kernel: the only code outside the DSL (decision 18).
//!
//! Each primitive is a row of data: its name, arity, effects and result type, and the Rust
//! that performs it. The partial evaluator reads the effects to decide what folds (a `pure`
//! primitive with known arguments runs at specialization time); nothing else about a
//! primitive is special. Groups: words, memory, terms, facts, rules, and the printer hook.
//! Continuation capture and resume are the `reset`/`shift` forms of `eval`.

// The machine half of the kernel: what printed (residual) code runs on. One frame and one
// calling convention for every printer, the entry cells blocks are entered through, the
// delimited continuations `reset`/`shift` print to, and the per-block cost rule.
pub mod abi;
pub mod cells;
pub mod cont;
pub mod cost;
pub mod frame;
pub mod print;
pub mod run;

pub use abi::{BlockId, Code, Exit, Next, Word};
pub use cells::{Cells, Dep, EntryCell};
pub use cont::{Cont, Stacks, capture, delimit, resume, undelimit};
pub use cost::{Decision, Ledger};
pub use frame::Frame;
pub use print::{Base, Built, Cost, Depth, Ladder};
pub use run::{Executor, Run};

use crate::fact::Facts;
use crate::rule::{Rule, Rules};
use crate::term::{Node, Store, Sym, T};
use crate::words;

/// What a primitive may do besides computing its result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    Pure,
    Alloc,
    Read,
    Write,
    Fact,
    Emit,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Fault {
    Type(&'static str, T),
    Arity(&'static str),
    Unbound(T),
    NotCallable(T),
    Bounds(T),
    Syntax(T),
    NoReset,
    /// Raised by the DSL with `fail!`.
    User(T),
}

/// The kernel state every primitive and `eval` work on.
#[derive(Default)]
pub struct Machine {
    pub store: Store,
    pub facts: Facts,
    pub rules: Rules,
    /// Allocated cells: an address is an index; a cell holds words (terms here, words in the
    /// residual: representation is a fact of the residual, decision 6).
    pub heap: Vec<Vec<T>>,
    pub globals: rustc_hash::FxHashMap<Sym, T>,
    /// What printer rules emitted, in order: `(printer term)`.
    pub emitted: Vec<(T, T)>,
    /// The program's standard output.
    pub out: Vec<u8>,
}

pub type PrimFn = fn(&mut Machine, &[T]) -> Result<T, Fault>;

pub struct Prim {
    pub name: &'static str,
    /// `None` for variadic.
    pub arity: Option<usize>,
    pub effect: Effect,
    /// The result's type fact, in the `type` lattice.
    pub result: &'static str,
    pub run: PrimFn,
}

const fn prim(name: &'static str, arity: Option<usize>, effect: Effect, result: &'static str, run: PrimFn) -> Prim {
    Prim { name, arity, effect, result, run }
}

use Effect::{Alloc, Emit, Fact as Facty, Pure, Read, Write};

/// The kernel table.
pub static PRIMS: &[Prim] = &[
    prim("+", Some(2), Pure, "num", |m, a| arith(m, a, i64::wrapping_add, |x, y| x + y)),
    prim("-", Some(2), Pure, "num", |m, a| arith(m, a, i64::wrapping_sub, |x, y| x - y)),
    prim("*", Some(2), Pure, "num", |m, a| arith(m, a, i64::wrapping_mul, |x, y| x * y)),
    prim("/", Some(2), Pure, "num", div),
    prim("rem", Some(2), Pure, "int", |m, a| int2(m, a, |x, y| x.checked_rem(y))),
    prim("band", Some(2), Pure, "int", |m, a| int2(m, a, |x, y| Some(x & y))),
    prim("bor", Some(2), Pure, "int", |m, a| int2(m, a, |x, y| Some(x | y))),
    prim("bxor", Some(2), Pure, "int", |m, a| int2(m, a, |x, y| Some(x ^ y))),
    prim("shl", Some(2), Pure, "int", |m, a| int2(m, a, |x, y| Some(x.wrapping_shl(y as u32)))),
    prim("shr", Some(2), Pure, "int", |m, a| int2(m, a, |x, y| Some(x.wrapping_shr(y as u32)))),
    prim("<", Some(2), Pure, "bool", |m, a| compare(m, a, |o| o.is_lt())),
    prim("<=", Some(2), Pure, "bool", |m, a| compare(m, a, |o| o.is_le())),
    prim("eq", Some(2), Pure, "bool", |m, a| Ok(truth(m, a[0] == a[1]))),
    prim("int?", Some(1), Pure, "bool", |m, a| Ok(truth(m, matches!(m.store.node(a[0]), Node::Int(_))))),
    prim("f64?", Some(1), Pure, "bool", |m, a| Ok(truth(m, matches!(m.store.node(a[0]), Node::F64(_))))),
    prim("sym?", Some(1), Pure, "bool", |m, a| Ok(truth(m, matches!(m.store.node(a[0]), Node::Sym(_))))),
    prim("list?", Some(1), Pure, "bool", |m, a| Ok(truth(m, matches!(m.store.node(a[0]), Node::List(_))))),
    prim("list", None, Pure, "list", |m, a| Ok(m.store.list(a))),
    prim("len", Some(1), Pure, "int", |m, a| Ok(m.store.int(items(m, a[0])?.len() as i64))),
    prim("item", Some(2), Pure, "any", item),
    prim("slice", Some(3), Pure, "list", slice),
    prim("concat", Some(2), Pure, "list", concat),
    prim("alloc", Some(1), Alloc, "int", alloc),
    prim("load", Some(2), Read, "any", load),
    prim("store!", Some(3), Write, "any", store_cell),
    prim("cell-len", Some(1), Read, "int", |m, a| { let addr = index(m, a[0], a[0], m.heap.len())?; Ok(m.store.int(m.heap[addr].len() as i64)) }),
    prim("cell->list", Some(3), Read, "list", cell_list),
    prim("term-id", Some(1), Pure, "int", |m, a| Ok(m.store.int(i64::from(a[0].0)))),
    prim("global", Some(1), Read, "list", global),
    prim("try-prim", Some(2), Pure, "list", try_prim),
    prim("join", Some(3), Pure, "any", |m, a| { let k = sym(m, a[0])?; Ok(m.facts.join(&mut m.store, k, a[1], a[2])) }),
    prim("leq", Some(3), Pure, "bool", |m, a| { let k = sym(m, a[0])?; let b = m.facts.leq(&mut m.store, k, a[1], a[2]); Ok(truth(m, b)) }),
    prim("fact", Some(2), Read, "any", |m, a| Ok(m.facts.get(a[0], sym(m, a[1])?).unwrap_or(m.store.nil))),
    prim("assert!", Some(3), Facty, "any", |m, a| { let k = sym(m, a[1])?; Ok(m.facts.assert(&mut m.store, a[0], k, a[2])) }),
    prim("depend!", Some(3), Facty, "any", |m, a| { let k = sym(m, a[1])?; m.facts.depend((a[0], k), a[2]); Ok(a[2]) }),
    prim("retire!", Some(1), Facty, "any", |m, a| { m.facts.retire(a[0]); Ok(a[0]) }),
    prim("retired?", Some(1), Read, "bool", |m, a| Ok(truth(m, m.facts.is_retired(a[0])))),
    prim("lattice!", Some(3), Facty, "any", |m, a| { let k = sym(m, a[0])?; m.facts.declare(k, a[1], a[2]); Ok(a[1]) }),
    prim("rule!", Some(1), Facty, "any", |m, a| { let r = Rule::parse(&m.store, a[0]).map_err(|e| Fault::Syntax(e.0))?; m.rules.add(r); Ok(a[0]) }),
    prim("rewrite", Some(2), Pure, "any", rewrite),
    prim("emit!", Some(2), Emit, "any", |m, a| { m.emitted.push((a[0], a[1])); Ok(a[1]) }),
    prim("out!", Some(1), Emit, "bytes", words::out),
    prim("fail!", Some(1), Emit, "any", |_, a| Err(Fault::User(a[0]))),
    prim("prim-info", Some(1), Pure, "list", prim_info),
    prim("bytes?", Some(1), Pure, "bool", words::is_bytes),
    prim("bytes-len", Some(1), Pure, "int", words::len),
    prim("byte-at", Some(2), Pure, "int", words::byte_at),
    prim("byte->bytes", Some(1), Pure, "bytes", words::from_byte),
    prim("bytes-concat", Some(2), Pure, "bytes", words::concat),
    prim("bytes-slice", Some(3), Pure, "bytes", words::slice),
    prim("bytes<", Some(2), Pure, "bool", words::less),
    prim("num->bytes", Some(1), Pure, "bytes", words::num_to_bytes),
    prim("bytes->num", Some(1), Pure, "num", words::bytes_to_num),
    prim("sym->bytes", Some(1), Pure, "bytes", words::sym_to_bytes),
    prim("bytes->sym", Some(1), Pure, "sym", words::bytes_to_sym),
    prim("f64", Some(1), Pure, "f64", words::to_f64),
    prim("int", Some(1), Pure, "int", words::to_int),
    prim("floor", Some(1), Pure, "f64", words::floor),
    prim("sqrt", Some(1), Pure, "f64", words::sqrt),
    prim("pow", Some(2), Pure, "f64", words::pow),
    prim("sin", Some(1), Pure, "f64", words::sin),
    prim("cos", Some(1), Pure, "f64", words::cos),
    prim("f64-fixed", Some(2), Pure, "bytes", words::fixed),
    prim("f64-exp", Some(2), Pure, "bytes", words::exp_form),
];

/// `(value)` when the symbol `a[0]` names a global, else `()`: lets DSL code (the partial
/// evaluator) read a definition without faulting on an unbound name.
fn global(m: &mut Machine, a: &[T]) -> Result<T, Fault> {
    let s = sym(m, a[0])?;
    Ok(match m.globals.get(&s) {
        Some(&v) => m.store.list(&[v]),
        None => m.store.nil,
    })
}

/// `(value)` of the primitive named `a[0]` applied to the list `a[1]`, or `()` when it
/// faults: the partial evaluator folds a pure row this way in code that may never run.
fn try_prim(m: &mut Machine, a: &[T]) -> Result<T, Fault> {
    let s = sym(m, a[0])?;
    let p = lookup(&m.store, s).ok_or(Fault::NotCallable(a[0]))?;
    let args = items(m, a[1])?.to_vec();
    Ok(match call(m, p, &args) {
        Ok(v) => m.store.list(&[v]),
        Err(_) => m.store.nil,
    })
}

/// `(name arity effect result)` for the primitive named by symbol `a[0]`, or `()`; the PE
/// reads effects from here (a `pure` row with known arguments folds).
fn prim_info(m: &mut Machine, a: &[T]) -> Result<T, Fault> {
    let s = sym(m, a[0])?;
    let Some(p) = lookup(&m.store, s) else { return Ok(m.store.nil) };
    let arity = match p.arity {
        Some(n) => m.store.int(n as i64),
        None => m.store.atom("any"),
    };
    let effect = m.store.atom(&format!("{:?}", p.effect).to_lowercase());
    let result = m.store.atom(p.result);
    Ok(m.store.list(&[a[0], arity, effect, result]))
}

/// The primitive named `s`.
#[must_use]
pub fn lookup(store: &Store, s: Sym) -> Option<&'static Prim> {
    PRIMS.iter().find(|p| p.name == store.name(s))
}

/// Calls `p` after checking its arity.
pub fn call(m: &mut Machine, p: &Prim, args: &[T]) -> Result<T, Fault> {
    if p.arity.is_some_and(|n| n != args.len()) {
        return Err(Fault::Arity(p.name));
    }
    (p.run)(m, args)
}

/// The DSL's booleans are the symbols `true` and `false`.
pub fn truth(m: &mut Machine, b: bool) -> T {
    m.store.atom(if b { "true" } else { "false" })
}

fn sym(m: &Machine, t: T) -> Result<Sym, Fault> {
    m.store.as_sym(t).ok_or(Fault::Type("sym", t))
}

fn int(m: &Machine, t: T) -> Result<i64, Fault> {
    m.store.as_int(t).ok_or(Fault::Type("int", t))
}

fn items(m: &Machine, t: T) -> Result<&[T], Fault> {
    m.store.items(t).ok_or(Fault::Type("list", t))
}

pub(crate) fn num(m: &Machine, t: T) -> Result<f64, Fault> {
    match m.store.node(t) {
        Node::Int(i) => Ok(*i as f64),
        Node::F64(b) => Ok(f64::from_bits(*b)),
        _ => Err(Fault::Type("num", t)),
    }
}

fn arith(m: &mut Machine, a: &[T], on_int: fn(i64, i64) -> i64, on_f64: fn(f64, f64) -> f64) -> Result<T, Fault> {
    if let (Some(x), Some(y)) = (m.store.as_int(a[0]), m.store.as_int(a[1])) {
        return Ok(m.store.int(on_int(x, y)));
    }
    let (x, y) = (num(m, a[0])?, num(m, a[1])?);
    Ok(m.store.f64(on_f64(x, y)))
}

fn div(m: &mut Machine, a: &[T]) -> Result<T, Fault> {
    if let (Some(x), Some(y)) = (m.store.as_int(a[0]), m.store.as_int(a[1])) {
        return x.checked_div(y).map(|q| m.store.int(q)).ok_or(Fault::Bounds(a[1]));
    }
    let (x, y) = (num(m, a[0])?, num(m, a[1])?);
    Ok(m.store.f64(x / y))
}

fn int2(m: &mut Machine, a: &[T], f: fn(i64, i64) -> Option<i64>) -> Result<T, Fault> {
    let r = f(int(m, a[0])?, int(m, a[1])?).ok_or(Fault::Bounds(a[1]))?;
    Ok(m.store.int(r))
}

fn compare(m: &mut Machine, a: &[T], f: fn(std::cmp::Ordering) -> bool) -> Result<T, Fault> {
    let ord = match (m.store.as_int(a[0]), m.store.as_int(a[1])) {
        (Some(x), Some(y)) => x.cmp(&y),
        _ => num(m, a[0])?.partial_cmp(&num(m, a[1])?).ok_or(Fault::Type("ordered", a[1]))?,
    };
    Ok(truth(m, f(ord)))
}

fn index(m: &Machine, t: T, i: T, len: usize) -> Result<usize, Fault> {
    usize::try_from(int(m, i)?).ok().filter(|&i| i < len).ok_or(Fault::Bounds(t))
}

fn item(m: &mut Machine, a: &[T]) -> Result<T, Fault> {
    let list = items(m, a[0])?;
    let i = index(m, a[0], a[1], list.len())?;
    Ok(items(m, a[0])?[i])
}

fn slice(m: &mut Machine, a: &[T]) -> Result<T, Fault> {
    let &[list, from, to] = a else { return Err(Fault::Arity("slice")) };
    let len = items(m, list)?.len();
    let from = index(m, list, from, len + 1)?;
    let to = index(m, list, to, len + 1)?.max(from);
    let part = items(m, list)?[from..to].to_vec();
    Ok(m.store.list(&part))
}

fn concat(m: &mut Machine, a: &[T]) -> Result<T, Fault> {
    let mut all = items(m, a[0])?.to_vec();
    all.extend_from_slice(items(m, a[1])?);
    Ok(m.store.list(&all))
}

fn alloc(m: &mut Machine, a: &[T]) -> Result<T, Fault> {
    let n = usize::try_from(int(m, a[0])?).map_err(|_| Fault::Bounds(a[0]))?;
    let nil = m.store.nil;
    m.heap.push(vec![nil; n]);
    Ok(m.store.int(m.heap.len() as i64 - 1))
}

fn cell(m: &Machine, a: &[T]) -> Result<(usize, usize), Fault> {
    let addr = index(m, a[0], a[0], m.heap.len())?;
    Ok((addr, index(m, a[1], a[1], m.heap[addr].len())?))
}

fn load(m: &mut Machine, a: &[T]) -> Result<T, Fault> {
    let (addr, i) = cell(m, a)?;
    Ok(m.heap[addr][i])
}

/// The words of cells `from..to` as a list (a copy; the cell is unchanged).
fn cell_list(m: &mut Machine, a: &[T]) -> Result<T, Fault> {
    let &[cell_t, from_t, to_t] = a else { return Err(Fault::Arity("cell->list")) };
    let addr = index(m, cell_t, cell_t, m.heap.len())?;
    let len = m.heap[addr].len();
    let from = index(m, from_t, from_t, len + 1)?;
    let to = index(m, to_t, to_t, len + 1)?.max(from);
    let part = m.heap[addr][from..to].to_vec();
    Ok(m.store.list(&part))
}

fn store_cell(m: &mut Machine, a: &[T]) -> Result<T, Fault> {
    let &[_, _, value] = a else { return Err(Fault::Arity("store!")) };
    let (addr, i) = cell(m, a)?;
    m.heap[addr][i] = value;
    Ok(value)
}

fn rewrite(m: &mut Machine, a: &[T]) -> Result<T, Fault> {
    let mut budget = usize::try_from(int(m, a[1])?).map_err(|_| Fault::Bounds(a[1]))?;
    Ok(m.rules.rewrite(&mut m.store, &m.facts, a[0], &mut budget))
}
