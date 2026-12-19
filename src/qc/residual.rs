//! Residual program data as Blocks: what mix and the generated compilers return (their own lists
//! are tables, a string is a symbol, `(quote "s")` a string literal, quoted source data a Block)
//! made the bootstrap compiler's input in the VM's store, the forms `reader` would read from
//! the data's text, without the text.

use crate::block::{Atom, Blocks, Head, Ref};
use crate::value::{TAG_BLOCK, TAG_TABLE, Value};
use crate::vm::{N, Vm};

/// Whether a datum is code, where a string literal is `(quote "s")`, or quoted data.
#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Code,
    Data,
}

const QUOTE: &[u8] = b"quote";

/// `v` as a form of `b` (`vm`'s store, taken out while building).
fn form(vm: &mut Vm, b: &mut Blocks, v: Value, mode: Mode) -> Ref {
    if let Some(s) = vm.str_bytes(v) {
        return b.symbol(s);
    }
    match (v.tag(), Vm::number(v)) {
        (TAG_BLOCK, _) => block(b, Ref::node(v.payload() as u32), mode),
        (TAG_TABLE, _) => {
            let items = vm.items(v);
            list(vm, b, &items, mode)
        }
        (_, Some(N::I(i))) => b.int(i),
        (_, Some(N::F(f))) => b.float(f),
        _ if v.is_nil() => Ref::head(Head::Nil),
        _ => Ref::bool(v == Value::TRUE),
    }
}

/// A table of program data: `(quote "s")` in code is the string literal, `(quote x)` quotes x as
/// data, anything else is a list.
fn list(vm: &mut Vm, b: &mut Blocks, items: &[Value], mode: Mode) -> Ref {
    let quote = Ref::head(Head::Quote);
    match items {
        &[q, x] if vm.str_bytes(q) == Some(QUOTE) => {
            let quoted = match vm.str_bytes(x) {
                Some(s) if mode == Mode::Code => b.string(s),
                _ => form(vm, b, x, Mode::Data),
            };
            b.node_of(&[quote, quoted])
        }
        _ => {
            let refs: Vec<Ref> = items.iter().map(|&x| form(vm, b, x, mode)).collect();
            b.node_of(&refs)
        }
    }
}

/// Source data in `b`: as it is when quoted; in code its strings are literals.
fn block(b: &mut Blocks, r: Ref, mode: Mode) -> Ref {
    if mode == Mode::Data {
        return r;
    }
    match b.list(r).map(<[Ref]>::to_vec) {
        Some(items) if b.quoted(r).is_none() => {
            let refs: Vec<Ref> = items.into_iter().map(|x| block(b, x, mode)).collect();
            b.node_of(&refs)
        }
        Some(_) => r,
        None if matches!(b.atom(r), Atom::Str(_)) => b.node_of(&[Ref::head(Head::Quote), r]),
        None => r,
    }
}

/// The residual program `r` (definitions, then the entry's name) as the forms of its entry's
/// chunk: the other definitions, then the entry's body.
pub fn chunk(vm: &mut Vm, b: &mut Blocks, r: Value) -> Ref {
    let mut items = vm.items(r);
    let entry = items.pop().and_then(|e| vm.str_bytes(e).map(<[u8]>::to_vec));
    let mut forms = Vec::with_capacity(items.len());
    let mut body = Vec::new();
    for d in items {
        let def = vm.items(d);
        let target = def.get(1).map(|&t| vm.items(t)).unwrap_or_default();
        if target.first().and_then(|&n| vm.str_bytes(n)) == entry.as_deref() {
            body = def[2..].iter().map(|&f| form(vm, b, f, Mode::Code)).collect();
            continue;
        }
        forms.push(form(vm, b, d, Mode::Code));
    }
    forms.extend(body);
    b.node_of(&forms)
}
