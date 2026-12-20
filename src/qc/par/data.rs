//! QuenchCode values as Blocks data, what VMs exchange (a heap pointer names a value of its own
//! VM only): a list is a node of its items, a string a string atom, a record (a table with keys
//! beyond a list) `(table key value ...)`, and a Block, quoted source data, `(quote node)` as in
//! residual programs. No list starts with a symbol, so neither form is a list. Decoding makes fresh values, as `map`'s results
//! are.

use crate::block::{Atom, Blocks, Head, Ref};
use crate::value::{TAG_BLOCK, TAG_TABLE, Value};
use crate::vm::{N, Roots, Vm};

/// `v` as a datum of `b`; Err (the error value) when `v` is not data: a function, or a table
/// holding one.
pub(crate) fn encode(vm: &mut Vm, b: &mut Blocks, v: Value) -> Result<Ref, Value> {
    // SAFETY: in-crate callers pass Values from the VM paired with `b`.
    unsafe { encode_unchecked(vm, b, v) }
}

/// Encodes a raw VM Value into Blocks data.
///
/// # Safety
/// `v` and every heap Value reachable from it must be live and owned by `vm`; `b` must be the
/// Blocks store associated with that VM.
pub unsafe fn encode_unchecked(vm: &mut Vm, b: &mut Blocks, v: Value) -> Result<Ref, Value> {
    if let Some(s) = vm.str_bytes(v) {
        let s = s.to_vec();
        return Ok(b.string(&s));
    }
    Ok(match (v.tag(), Vm::number(v)) {
        (TAG_TABLE, _) => list(vm, b, v)?,
        (TAG_BLOCK, _) => {
            let node = b.copy(&vm.blocks, Ref::node(v.payload() as u32));
            b.node_of(&[Ref::head(Head::Quote), node])
        }
        (_, Some(N::I(i))) => b.int(i),
        (_, Some(N::F(f))) => b.float(f),
        _ if v.is_nil() => Ref::NIL,
        _ if v == Value::TRUE || v == Value::FALSE => Ref::bool(v == Value::TRUE),
        _ => return Err(not_data(vm, v)),
    })
}

fn list(vm: &mut Vm, b: &mut Blocks, t: Value) -> Result<Ref, Value> {
    let items = vm.items(t);
    let mut entries = Vec::new();
    let mut k = Value::NIL;
    while let Some((key, v)) = vm.next(t, k)? {
        entries.extend([key, v]);
        k = key;
    }
    let base = b.base();
    if entries.len() != 2 * items.len() {
        b.push(Ref::head(Head::Table));
    }
    for x in if entries.len() == 2 * items.len() { items } else { entries } {
        let r = encode(vm, b, x)?;
        b.push(r);
    }
    Ok(b.close(base))
}

#[cold]
fn not_data(vm: &mut Vm, v: Value) -> Value {
    let shown = vm.print_value(v);
    vm.string(&[b"par-map: not Blocks data: ".as_slice(), &shown].concat())
}

/// The error value `e` as a datum of `b`: itself when it is data, else its printed text.
pub(crate) fn error(vm: &mut Vm, b: &mut Blocks, e: Value) -> Ref {
    // SAFETY: in-crate callers pass an error from `vm`.
    unsafe { error_unchecked(vm, b, e) }
}

/// Encodes a raw error Value into Blocks data.
///
/// # Safety
/// `e` and every heap Value reachable from it must be live and owned by `vm`; `b` must be the
/// Blocks store associated with that VM.
pub unsafe fn error_unchecked(vm: &mut Vm, b: &mut Blocks, e: Value) -> Ref {
    encode(vm, b, e).unwrap_or_else(|_| {
        let shown = vm.print_value(e);
        b.string(&shown)
    })
}

/// The datum `r` of `b` as a value of `vm`, its tables rooted in `roots`.
pub fn decode(vm: &mut Vm, roots: &mut Roots, b: &Blocks, r: Ref) -> Value {
    value(vm, roots, b, r)
}

fn value(vm: &mut Vm, roots: &mut Roots, b: &Blocks, r: Ref) -> Value {
    if let Some(x) = b.quoted(r) {
        let node = vm.blocks.copy(b, x);
        vm.adopt_syms();
        return vm.block_value(node);
    }
    match b.atom(r) {
        Atom::Node(n) if b.items(n).first() == Some(&Ref::head(Head::Table)) => record(vm, roots, b, &b.items(n)[1..]),
        Atom::Node(n) => {
            let items = b.items(n);
            let t = vm.table_with(items.len(), 0);
            let t = roots.push(vm, t);
            for (i, &x) in items.iter().enumerate() {
                let v = value(vm, roots, b, x);
                vm.set(t, Value::int(i as i64 + 1), v).expect("an integer key");
            }
            t
        }
        Atom::Sym(s) | Atom::Str(s) => vm.string(s),
        Atom::Int(i) => vm.int(i),
        Atom::Float(f) => Value::float(f),
        Atom::Bool(x) => Value::bool(x),
        Atom::Nil => Value::NIL,
    }
}

/// The record of `pairs`, its keys and values alternating.
fn record(vm: &mut Vm, roots: &mut Roots, b: &Blocks, pairs: &[Ref]) -> Value {
    let t = vm.table_with(0, pairs.len() / 2);
    let t = roots.push(vm, t);
    for kv in pairs.as_chunks::<2>().0 {
        let k = value(vm, roots, b, kv[0]);
        let k = roots.push(vm, k);
        let v = value(vm, roots, b, kv[1]);
        vm.set(t, k, v).expect("a key of a table");
    }
    t
}
