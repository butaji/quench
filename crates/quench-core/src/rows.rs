//! Kernel rows over numbers, predicates, lists, cells and hashing. Each body is generic over
//! `Domain`: the term world (`eval`) and the word world (`heap`) run the same code.

use std::cmp::Ordering;

use crate::cost::CALL;
use crate::domain::{Domain, Outcome};
use crate::kernel::{Effect, Fault, Prim};

/// The integer `v` is, or a type fault.
pub(crate) fn as_i64<D: Domain>(d: &D, v: D::Value) -> Result<i64, Fault<D::Value>> {
    d.as_int(v).ok_or(Fault::Type("int", v))
}

/// The integer a double holds exactly, if it holds one.
pub(crate) fn exact_int(x: f64) -> Option<i64> {
    (x.fract() == 0.0 && x >= i64::MIN as f64 && x < i64::MAX as f64).then_some(x as i64)
}

/// The number `v` is, as a double.
pub(crate) fn num<D: Domain>(d: &D, v: D::Value) -> Result<f64, Fault<D::Value>> {
    d.num(v).ok_or(Fault::Type("num", v))
}

/// The list `v` is, or a type fault.
fn list_of<D: Domain>(d: &D, v: D::Value) -> Result<&[D::Value], Fault<D::Value>> {
    d.items(v).ok_or(Fault::Type("list", v))
}

/// `i` as an index below `len`, or a bounds fault on `t`.
fn index<D: Domain>(d: &D, t: D::Value, i: D::Value, len: usize) -> Result<usize, Fault<D::Value>> {
    usize::try_from(as_i64(d, i)?).ok().filter(|&k| k < len).ok_or(Fault::Bounds(t))
}

/// The cell `t` is (its address) and its elements.
fn cell_of<D: Domain>(d: &D, t: D::Value) -> Result<(usize, &[D::Value]), Fault<D::Value>> {
    let addr = d.cell_addr(t).ok_or(Fault::Type("cell", t))?;
    let cell = d.cell_items(addr).ok_or(Fault::Bounds(t))?;
    Ok((addr, cell))
}

/// Integer arithmetic when both operands are integers (wrapping), else double arithmetic.
fn arith<D: Domain>(d: &mut D, a: &[D::Value], on_int: fn(i64, i64) -> i64, on_f64: fn(f64, f64) -> f64) -> Outcome<D::Value> {
    if let (Some(x), Some(y)) = (d.as_int(a[0]), d.as_int(a[1])) {
        return Ok(d.int(on_int(x, y)));
    }
    let (x, y) = (num(d, a[0])?, num(d, a[1])?);
    Ok(d.f64(on_f64(x, y)))
}

pub fn add<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    arith(d, a, i64::wrapping_add, |x, y| x + y)
}

pub fn sub<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    arith(d, a, i64::wrapping_sub, |x, y| x - y)
}

pub fn mul<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    arith(d, a, i64::wrapping_mul, |x, y| x * y)
}

/// Integer division faults on a zero divisor or overflow; doubles divide as IEEE.
pub fn div<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    if let (Some(x), Some(y)) = (d.as_int(a[0]), d.as_int(a[1])) {
        let q = x.checked_div(y).ok_or(Fault::Bounds(a[1]))?;
        return Ok(d.int(q));
    }
    let (x, y) = (num(d, a[0])?, num(d, a[1])?);
    Ok(d.f64(x / y))
}

/// Integer bit or arithmetic that may fail (`None` faults on the second operand).
fn int2<D: Domain>(d: &mut D, a: &[D::Value], f: fn(i64, i64) -> Option<i64>) -> Outcome<D::Value> {
    let r = f(as_i64(d, a[0])?, as_i64(d, a[1])?).ok_or(Fault::Bounds(a[1]))?;
    Ok(d.int(r))
}

pub fn rem<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    int2(d, a, i64::checked_rem)
}

pub fn band<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    int2(d, a, |x, y| Some(x & y))
}

pub fn bor<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    int2(d, a, |x, y| Some(x | y))
}

pub fn bxor<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    int2(d, a, |x, y| Some(x ^ y))
}

pub fn shl<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    int2(d, a, |x, y| Some(x.wrapping_shl(y as u32)))
}

pub fn shr<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    int2(d, a, |x, y| Some(x.wrapping_shr(y as u32)))
}

/// Orders two integers exactly, or two numbers as doubles (unordered NaN faults).
fn compare<D: Domain>(d: &mut D, a: &[D::Value], holds: fn(Ordering) -> bool) -> Outcome<D::Value> {
    let ord = match (d.as_int(a[0]), d.as_int(a[1])) {
        (Some(x), Some(y)) => x.cmp(&y),
        _ => num(d, a[0])?.partial_cmp(&num(d, a[1])?).ok_or(Fault::Type("ordered", a[1]))?,
    };
    Ok(d.truth(holds(ord)))
}

pub fn lt<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    compare(d, a, Ordering::is_lt)
}

pub fn le<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    compare(d, a, Ordering::is_le)
}

/// A predicate row: the truth value of `holds` on the first argument.
fn predicate<D: Domain>(d: &mut D, a: &[D::Value], holds: fn(&D, D::Value) -> bool) -> Outcome<D::Value> {
    let b = holds(d, a[0]);
    Ok(d.truth(b))
}

pub fn equal<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    let same = d.eq(a[0], a[1]);
    Ok(d.truth(same))
}

pub fn is_int<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    predicate(d, a, |d, v| d.as_int(v).is_some())
}

pub fn is_f64<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    predicate(d, a, |d, v| d.as_f64(v).is_some())
}

pub fn is_sym<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    predicate(d, a, |d, v| d.is_sym(v))
}

pub fn is_list<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    predicate(d, a, |d, v| d.is_list(v))
}

pub fn is_fn<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    predicate(d, a, |d, v| d.is_fn(v))
}

/// The fixed parameter count of a function, or `VARIADIC` (-1) when it takes a list of arguments.
pub fn fn_arity<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    let n = d.arity(a[0]).ok_or(Fault::Type("fn", a[0]))?;
    Ok(d.int(n))
}

pub fn list<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    Ok(d.list(a))
}

/// The run's input, as the host gave it.
pub fn run_input<D: Domain>(d: &mut D, _: &[D::Value]) -> Outcome<D::Value> {
    Ok(d.run_input())
}

pub fn len<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    let n = list_of(d, a[0])?.len();
    Ok(d.int(n as i64))
}

pub fn item<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    let list = list_of(d, a[0])?;
    let i = index(d, a[0], a[1], list.len())?;
    Ok(list[i])
}

pub fn slice<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    let &[list, from, to] = a else { return Err(Fault::Arity("slice")) };
    let len = list_of(d, list)?.len();
    let from = index(d, list, from, len + 1)?;
    let to = index(d, list, to, len + 1)?.max(from);
    let part = list_of(d, list)?[from..to].to_vec();
    Ok(d.list(&part))
}

pub fn concat<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    let mut all = list_of(d, a[0])?.to_vec();
    all.extend_from_slice(list_of(d, a[1])?);
    Ok(d.list(&all))
}

pub fn alloc<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    let n = usize::try_from(as_i64(d, a[0])?).map_err(|_| Fault::Bounds(a[0]))?;
    Ok(d.cell_new(n))
}

pub fn load<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    let (_, cell) = cell_of(d, a[0])?;
    let i = index(d, a[1], a[1], cell.len())?;
    Ok(cell[i])
}

pub fn store_cell<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    let &[cell_t, i_t, value] = a else { return Err(Fault::Arity("store!")) };
    let (addr, cell) = cell_of(d, cell_t)?;
    let i = index(d, i_t, i_t, cell.len())?;
    d.cell_store(addr, i, value).ok_or(Fault::Bounds(i_t))?;
    Ok(value)
}

pub fn cell_len<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    let (_, cell) = cell_of(d, a[0])?;
    let n = cell.len();
    Ok(d.int(n as i64))
}

/// The elements `from..to` of a cell as a list (a copy; the cell is unchanged).
pub fn cell_list<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    let &[cell_t, from_t, to_t] = a else { return Err(Fault::Arity("cell->list")) };
    let (_, cell) = cell_of(d, cell_t)?;
    let from = index(d, from_t, from_t, cell.len() + 1)?;
    let to = index(d, to_t, to_t, cell.len() + 1)?.max(from);
    let part = cell[from..to].to_vec();
    Ok(d.list(&part))
}

/// The hash of a value, as an integer. Equal values give equal results in each world.
pub fn term_id<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    let h = d.hash(a[0]);
    Ok(d.int(h as i64))
}

/// The multiplier that spreads a hash over an open-addressing cell's slots.
const HASH_SPREAD: i64 = 2_654_435;
/// The words of one slot of a hash cell: its key, then its value.
const SLOT_WORDS: usize = 2;
/// The last word of a table header: the array cell, the array length, then the hash cell (nil
/// before the first hash key), at words 0, 1 and this one.
const HASH_WORD: usize = 2;

/// The slot of `key` in a hash cell: a linear probe from the key's spread hash, stopping at the
/// key or at a nil key (the empty slot where it would go). The cell's length is `2 * capacity`,
/// the capacity a power of two.
fn probe<D: Domain>(d: &D, cell: &[D::Value], key: D::Value) -> Result<usize, Fault<D::Value>> {
    let slots = cell.len() / SLOT_WORDS;
    let mask = slots.checked_sub(1).ok_or(Fault::Bounds(key))? as i64;
    let nil = d.nil();
    let mut slot = (d.hash(key) as i64).wrapping_mul(HASH_SPREAD) & mask;
    for _ in 0..slots {
        let k = cell[SLOT_WORDS * slot as usize];
        if d.eq(k, nil) || d.eq(k, key) {
            return Ok(slot as usize);
        }
        slot = (slot + 1) & mask;
    }
    Err(Fault::Bounds(key))
}

pub fn hash_find<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    let &[cell_t, key] = a else { return Err(Fault::Arity("hash-find")) };
    let (_, cell) = cell_of(d, cell_t)?;
    let slot = probe(d, cell, key)?;
    Ok(d.int(slot as i64))
}

/// A float key with an integral value, as that integer; every other key is itself.
fn normal_key<D: Domain>(d: &mut D, key: D::Value) -> D::Value {
    match d.as_f64(key).and_then(exact_int) {
        Some(i) => d.int(i),
        None => key,
    }
}

/// The value under `key` in the table whose header is `header`: the array part for integer keys
/// in `1..=n`, else the hash part (a nil where the key is absent, and where it holds a tombstone).
fn table_value<D: Domain>(d: &D, header: &[D::Value], key: D::Value) -> Outcome<D::Value> {
    let &[array_t, n_t, hash_t] = header.get(..=HASH_WORD).ok_or(Fault::Bounds(key))? else {
        return Err(Fault::Bounds(key));
    };
    if let Some(i) = d.as_int(key).filter(|&i| i >= 1 && d.as_int(n_t).is_some_and(|n| i <= n)) {
        let (_, array) = cell_of(d, array_t)?;
        return array.get(i as usize - 1).copied().ok_or(Fault::Bounds(key));
    }
    if d.eq(hash_t, d.nil()) {
        return Ok(d.nil());
    }
    let (_, hash) = cell_of(d, hash_t)?;
    Ok(hash[SLOT_WORDS * probe(d, hash, key)? + 1])
}

/// `(table-get header key)`: the value under `key`, or nil. The key is normalized first (an
/// integral float is its integer), so `t[1.0]` is `t[1]`.
pub fn table_get<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    let &[header_t, key_t] = a else { return Err(Fault::Arity("table-get")) };
    let key = normal_key(d, key_t);
    let (_, header) = cell_of(d, header_t)?;
    table_value(d, header, key)
}

/// Raises the user fault carrying `a[0]`.
pub fn fail<D: Domain>(_: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    Err(Fault::User(a[0]))
}

/// The name of an effect, as the DSL reads it (`pure`, `read`, ...).
const fn effect_name(e: Effect) -> &'static str {
    match e {
        Effect::Pure => "pure",
        Effect::Alloc => "alloc",
        Effect::Read => "read",
        Effect::Write => "write",
        Effect::Fact => "fact",
        Effect::Emit => "emit",
    }
}

/// The symbol `a[0]`, or a type fault.
fn sym_of<D: Domain>(d: &D, v: D::Value) -> Result<(), Fault<D::Value>> {
    if d.is_sym(v) { Ok(()) } else { Err(Fault::Type("sym", v)) }
}

/// `(row-units name)`: the units one call of the kernel row `name` costs, or `()` when there is no
/// such row. The partial evaluator weighs a body's rows by it.
pub fn row_units<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    sym_of(d, a[0])?;
    let Some(p) = d.prim_named(a[0]) else { return Ok(d.nil()) };
    Ok(d.int(i64::try_from(p.cost().price.ir).unwrap_or(i64::MAX)))
}

/// `(call-units)`: the units of one residual call's overhead (`cost::CALL`), what unfolding a
/// callee saves.
pub fn call_units<D: Domain>(d: &mut D, _: &[D::Value]) -> Outcome<D::Value> {
    Ok(d.int(i64::try_from(CALL.units()).unwrap_or(i64::MAX)))
}

/// `(name arity effect result reference)` for the primitive named by symbol `a[0]`, or `()`; the
/// PE reads effects from here (a `pure` row with known arguments folds), and the reference body
/// of a row (`()` when it has none) from the last item.
pub fn prim_info<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    sym_of(d, a[0])?;
    let Some(p) = d.prim_named(a[0]) else { return Ok(d.nil()) };
    let arity = match p.arity {
        Some(n) => d.int(n as i64),
        None => d.sym("any"),
    };
    let effect = d.sym(effect_name(p.effect));
    let result = d.sym(p.result);
    let reference = match crate::kernel::reference_of(p.name) {
        Some(name) => d.sym(name),
        None => d.nil(),
    };
    Ok(d.list(&[a[0], arity, effect, result, reference]))
}

/// `(ir ir_per_item alloc_bytes alloc_bytes_per_item retained_bytes cold_pages)`: the declared cost
/// of the primitive named by symbol `a[0]` (the order of `PrimCost`), or `()`. Separate from
/// `prim-info` so that the partial evaluator's per-site lookup allocates nothing extra.
pub fn prim_cost<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    sym_of(d, a[0])?;
    let Some(p) = d.prim_named(a[0]) else { return Ok(d.nil()) };
    Ok(cost_fields(d, p))
}

/// The cost fields of `p` as a list.
fn cost_fields<D: Domain>(d: &mut D, p: &Prim) -> D::Value {
    let c = p.cost().price;
    let fields = [c.ir, c.ir_per_item, c.alloc_bytes, c.alloc_bytes_per_item, c.retained_bytes, c.cold_pages];
    let items: [D::Value; 6] = std::array::from_fn(|i| d.int(i64::try_from(fields[i]).unwrap_or(i64::MAX)));
    d.list(&items)
}

/// `(value)` of the primitive named `a[0]` applied to the list `a[1]`, or `()` when it
/// faults or has no row in this world: the partial evaluator folds a pure row this way in
/// code that may never run.
pub fn try_prim<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    sym_of(d, a[0])?;
    let p = d.prim_named(a[0]).ok_or(Fault::NotCallable(a[0]))?;
    let args = d.items(a[1]).ok_or(Fault::Type("list", a[1]))?.to_vec();
    Ok(match d.call_prim(p, &args) {
        Some(Ok(v)) => d.list(&[v]),
        _ => d.nil(),
    })
}

/// `(value)` when the symbol `a[0]` names a global, else `()`: lets DSL code (the partial
/// evaluator) read a definition without faulting on an unbound name.
pub fn global<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    sym_of(d, a[0])?;
    Ok(match d.global_value(a[0]) {
        Some(v) => d.list(&[v]),
        None => d.nil(),
    })
}
