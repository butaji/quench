//! QuenchCode values as Blocks data, what VMs exchange (a heap pointer names a value of its own
//! VM only): a list is a node of its items, a string a string atom, and a Block, quoted source
//! data, `(quote node)` as in residual programs. Decoding makes fresh values, as `map`'s results
//! are.

use crate::block::{Atom, Blocks, Head, Ref};
use crate::value::{TAG_BLOCK, TAG_TABLE, Value};
use crate::vm::{N, Vm};

/// `v` as a datum of `b`; Err (the error value) when `v` is not data: a function, or a table
/// with entries beyond its list.
pub fn encode(vm: &mut Vm, b: &mut Blocks, v: Value) -> Result<Ref, Value> {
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
    let (mut entries, mut k) = (0, Value::NIL);
    while let Some((key, _)) = vm.next(t, k)? {
        (entries, k) = (entries + 1, key);
    }
    if entries != items.len() {
        return Err(not_data(vm, t));
    }
    let base = b.base();
    for x in items {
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
pub fn error(vm: &mut Vm, b: &mut Blocks, e: Value) -> Ref {
    encode(vm, b, e).unwrap_or_else(|_| {
        let shown = vm.print_value(e);
        b.string(&shown)
    })
}

/// The datum `r` of `b` as a value of `vm`, rooted until the caller's next allocation.
pub fn decode(vm: &mut Vm, b: &Blocks, r: Ref) -> Value {
    let mark = vm.registry.len();
    let v = value(vm, b, r);
    vm.registry.truncate(mark);
    v
}

fn value(vm: &mut Vm, b: &Blocks, r: Ref) -> Value {
    if let Some(x) = b.quoted(r) {
        let node = vm.blocks.copy(b, x);
        vm.adopt_syms();
        return vm.block_value(node);
    }
    match b.atom(r) {
        Atom::Node(n) => {
            let items = b.items(n);
            let t = vm.table_with(items.len(), 0);
            vm.registry.push(t);
            for (i, &x) in items.iter().enumerate() {
                let v = value(vm, b, x);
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
