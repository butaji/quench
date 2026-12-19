//! Residual program data as Blocks: what mix and the generated compilers return (their own lists
//! are tables, a string is a symbol, `(quote "s")` a string literal, quoted source data a Block)
//! made the bootstrap compiler's input in the VM's store, the forms `reader` would read from
//! the data's text, without the text.

use crate::block::{Atom, Blocks, Head, Ref};
use crate::heap::table::Table;
use crate::value::{TAG_BLOCK, TAG_TABLE, Value};
use crate::vm::{N, Vm};

/// Whether a datum is code, where a string literal is `(quote "s")`, or quoted data.
#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Code,
    Data,
}

const QUOTE: &[u8] = b"quote";

/// The symbols made so far, by the VM string they were made of: each residual name is interned
/// once, however often it occurs.
type Names = std::collections::HashMap<u64, Ref, std::hash::BuildHasherDefault<crate::qc::builder::WordHasher>>;

/// `v` as a form of `b` (`vm`'s store, taken out while building).
fn form(vm: &mut Vm, b: &mut Blocks, v: Value, mode: Mode, names: &mut Names) -> Ref {
    if let Some(s) = vm.str_bytes(v) {
        return *names.entry(v.0).or_insert_with(|| b.symbol(s));
    }
    match (v.tag(), Vm::number(v)) {
        (TAG_BLOCK, _) => block(b, Ref::node(v.payload() as u32), mode),
        (TAG_TABLE, _) => list(vm, b, v, mode, names),
        (_, Some(N::I(i))) => b.int(i),
        (_, Some(N::F(f))) => b.float(f),
        _ if v.is_nil() => Ref::head(Head::Nil),
        _ => Ref::bool(v == Value::TRUE),
    }
}

/// The items of list `t`: its array part (residual lists are built by appending).
fn items(t: Value) -> &'static [Value] {
    // SAFETY: a table value references a live table, and nothing allocates in the VM while the
    // residual is read.
    unsafe { (*t.as_ptr::<Table>()).arr() }
}

/// A table of program data: `(quote "s")` in code is the string literal, `(quote x)` quotes x as
/// data, anything else is a list.
fn list(vm: &mut Vm, b: &mut Blocks, t: Value, mode: Mode, names: &mut Names) -> Ref {
    let quote = Ref::head(Head::Quote);
    let all = items(t);
    let n = all.iter().position(|v| v.is_nil()).unwrap_or(all.len());
    match all[..n] {
        [q, x] if vm.str_bytes(q) == Some(QUOTE) => {
            let quoted = match vm.str_bytes(x) {
                Some(s) if mode == Mode::Code => b.string(s),
                _ => form(vm, b, x, Mode::Data, names),
            };
            b.node_of(&[quote, quoted])
        }
        _ => {
            let base = b.base();
            for &x in &all[..n] {
                let r = form(vm, b, x, mode, names);
                b.push(r);
            }
            b.close(base)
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

/// Definition-local names (`spec-def`'s "names": variable to its name for messages) entered in
/// `names`, so the definition reads with them; the variables, to forget after it.
fn named(vm: &mut Vm, b: &mut Blocks, t: Value, names: &mut Names) -> Vec<u64> {
    let mut renamed = Vec::new();
    let mut k = Value::NIL;
    while let Some((v, n)) = t.is(TAG_TABLE).then(|| vm.next(t, k).ok().flatten()).flatten() {
        if let Some(s) = vm.str_bytes(n) {
            names.insert(v.0, b.symbol(s));
            renamed.push(v.0);
        }
        k = v;
    }
    renamed
}

/// The residual program `r` (definitions, then the entry's name) as the forms of its entry's
/// chunk: the other definitions, then the entry's body.
pub fn chunk(vm: &mut Vm, b: &mut Blocks, r: Value) -> Ref {
    let mut names = Names::default();
    let mut items = vm.items(r);
    let entry = items.pop().and_then(|e| vm.str_bytes(e).map(<[u8]>::to_vec));
    let mut forms = Vec::with_capacity(items.len());
    let mut body = Vec::new();
    let key = vm.string(b"names");
    for d in items {
        let t = vm.get(d, key);
        let renamed = named(vm, b, t, &mut names);
        let def = vm.items(d);
        let target = def.get(1).map(|&t| vm.items(t)).unwrap_or_default();
        if target.first().and_then(|&n| vm.str_bytes(n)) == entry.as_deref() {
            body = def[2..].iter().map(|&f| form(vm, b, f, Mode::Code, &mut names)).collect();
        } else {
            forms.push(form(vm, b, d, Mode::Code, &mut names));
        }
        renamed.into_iter().for_each(|v| _ = names.remove(&v));
    }
    forms.extend(body);
    b.node_of(&forms)
}
