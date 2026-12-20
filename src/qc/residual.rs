//! Residual program data as Blocks: what mix and the generated compilers return (their own lists
//! are tables, a string is a symbol, `(quote "s")` a string literal, quoted source data a Block)
//! made the QuenchCode emitter's input in the VM's store, the forms `reader` would read from
//! the data's text, without the text.
//!
//! A residual form is a Block node, made by the `code` primitive (primitives.rs) from its items, or
//! grown by `put!` past its end (`code-add!`). A node at or above `code_from` (the store's size when
//! the generated compiler ran) is code already and is used as it is; a node below it is source data,
//! whose strings a code position makes literals. A heap table (a list, a tuple) is converted when it
//! becomes an item of a node.

use crate::block::{Atom, Blocks, Head, Kind, Ref};
use crate::heap::str::{NO_SYM, Str};
use crate::heap::table::Table;
use crate::value::{TAG_BLOCK, TAG_STR, TAG_TABLE, Value};
use crate::vm::host::Host;
use crate::vm::{N, Vm, str_bytes_of_trusted as str_bytes_of};

/// Whether a datum is code, where a string literal is `(quote "s")`, or quoted data.
#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    Code,
    Data,
}

const QUOTE: &[u8] = b"quote";

/// The symbol of heap string `s` in `b`, the store of its VM: interned at the first conversion,
/// read from the string after (`Str::sym`). Equal bytes are one string, so one symbol.
///
/// # Safety
/// `s` must reference a live string.
pub unsafe fn sym(b: &mut Blocks, s: *mut Str) -> u32 {
    unsafe {
        if (*s).sym == NO_SYM {
            (*s).sym = b.syms.intern(Str::bytes(s));
        }
        (*s).sym
    }
}

/// `v` as a form of `b`: a string a symbol, a node as `block` makes it, a table as `node` makes
/// its items.
pub(crate) fn form(host: &Host, b: &mut Blocks, v: Value, mode: Mode) -> Ref {
    // SAFETY: internal callers pass values from the VM paired with `b`.
    unsafe { form_unchecked(host, b, v, mode) }
}

/// Converts a raw Value to residual Blocks data.
///
/// # Safety
/// Heap values in `v` must be live and belong to the VM whose Block store is `b`.
pub unsafe fn form_unchecked(host: &Host, b: &mut Blocks, v: Value, mode: Mode) -> Ref {
    if v.is(TAG_STR) {
        // SAFETY: a string value references a live string.
        return Ref::of(Kind::Sym, unsafe { sym(b, v.as_ptr()) });
    }
    match (v.tag(), Vm::number(v)) {
        (TAG_BLOCK, _) if let Some(id) = v.record_id() => {
            node(host, b, host.records.as_ref().expect("record Value requires scratch records").items(id), mode)
        }
        (TAG_BLOCK, _) => block(host.code_from, b, Ref::node(v.payload() as u32), mode),
        (TAG_TABLE, _) => node(host, b, items(v), mode),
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

/// The node of the residual items `all` (a list's, or a primitive's arguments): up to the first
/// nil. `(quote x)` is the string literal for a string in code, else x as data.
#[inline]
pub(crate) fn node(host: &Host, b: &mut Blocks, all: &[Value], mode: Mode) -> Ref {
    // SAFETY: internal callers pass values from the VM paired with `b`.
    unsafe { node_unchecked(host, b, all, mode) }
}

/// Converts raw node items to residual Blocks data.
///
/// # Safety
/// Every heap value in `all` must be live and belong to the VM whose Block store is `b`.
pub unsafe fn node_unchecked(host: &Host, b: &mut Blocks, all: &[Value], mode: Mode) -> Ref {
    let n = all.iter().position(|v| v.is_nil()).unwrap_or(all.len());
    match all[..n] {
        [q, x] if str_bytes_of(q) == Some(QUOTE) => {
            let quoted = match x.is(TAG_STR) {
                // SAFETY: a string value references a live string.
                true if mode == Mode::Code => Ref::of(Kind::Str, unsafe { sym(b, x.as_ptr()) }),
                _ => form(host, b, x, Mode::Data),
            };
            b.node_of(&[Ref::head(Head::Quote), quoted])
        }
        _ => {
            let base = b.base();
            for &x in &all[..n] {
                let r = form(host, b, x, mode);
                b.push(r);
            }
            b.close(base)
        }
    }
}

/// Source data `r` in `mode`: as it is when quoted; in code its strings are literals. A code
/// node is as it is.
fn block(code_from: u32, b: &mut Blocks, r: Ref, mode: Mode) -> Ref {
    let code = r.kind() == Kind::Node && r.payload() >= code_from;
    if mode == Mode::Data || code {
        return r;
    }
    match b.list(r).map(<[Ref]>::to_vec) {
        Some(items) if b.quoted(r).is_none() => {
            let refs: Vec<Ref> = items.into_iter().map(|x| block(code_from, b, x, mode)).collect();
            b.node_of(&refs)
        }
        Some(_) => r,
        None if matches!(b.atom(r), Atom::Str(_)) => b.node_of(&[Ref::head(Head::Quote), r]),
        None => r,
    }
}

/// A fresh node of the items of `r` (a node), each as `form` makes it in code: a copy to change.
pub fn copy_node(code_from: u32, b: &mut Blocks, r: Ref) -> Ref {
    let items = b.items(r.payload()).to_vec();
    let refs: Vec<Ref> = items.into_iter().map(|x| block(code_from, b, x, Mode::Code)).collect();
    b.node_of(&refs)
}

/// Definition `d`'s names node: `(define sig body (names v n ...))` has one, the variables' display
/// names (`spec-def`), as the fourth item.
fn names_node(b: &Blocks, d: Ref) -> Option<Ref> {
    let &[h, _, _, names] = b.list(d)? else { return None };
    (h == Ref::head(Head::Define) && matches!(b.head_form(names), Some((Head::Names, _)))).then_some(names)
}

/// The renames of a names node: each variable's symbol to its display symbol.
/// Sorted by symbol, for `rename`'s binary search.
fn renames(b: &Blocks, names: Ref) -> Vec<(u32, Ref)> {
    let mut v: Vec<(u32, Ref)> = b.kids(names.payload()).as_chunks::<2>().0.iter().map(|p| (p[0].payload(), p[1])).collect();
    v.sort_unstable_by_key(|p| p.0);
    v
}

/// `r` with the symbols `names` renames replaced: a node is copied only where an item changed.
fn rename(b: &mut Blocks, r: Ref, names: &[(u32, Ref)]) -> Ref {
    match r.kind() {
        Kind::Node => {
            let n = b.items(r.payload()).len();
            let mut out: Option<Vec<Ref>> = None;
            for i in 0..n {
                let x = b.items(r.payload())[i];
                let y = rename(b, x, names);
                if y != x && out.is_none() {
                    out = Some(b.items(r.payload())[..i].to_vec());
                }
                if let Some(o) = &mut out {
                    o.push(y);
                }
            }
            match out {
                Some(o) => b.node_of(&o),
                None => r,
            }
        }
        Kind::Sym => names.binary_search_by_key(&r.payload(), |p| p.0).map_or(r, |i| names[i].1),
        _ => r,
    }
}

/// Definition `d` without its names node (`d` itself when it has none), as the printer shows it.
pub fn unnamed(b: &mut Blocks, d: Ref) -> Ref {
    match names_node(b, d) {
        Some(_) => {
            let kept = b.items(d.payload())[..3].to_vec();
            b.node_of(&kept)
        }
        None => d,
    }
}

/// The residual program `r` (definitions, then the entry's name) as the forms of its entry's
/// chunk: the other definitions, then the entry's body. A definition's names rename its variables
/// and are left out.
pub(crate) fn chunk(vm: &mut Vm, b: &mut Blocks, r: Value) -> Ref {
    // SAFETY: internal callers pair `r` and `b` with the owning VM.
    unsafe { chunk_unchecked(vm, b, r) }
}

/// Converts a raw residual program Value into its entry chunk.
///
/// # Safety
/// `r` and every heap value reachable from it must be live and owned by `vm`; `b` must be the
/// Block store associated with that VM.
pub unsafe fn chunk_unchecked(vm: &mut Vm, b: &mut Blocks, r: Value) -> Ref {
    let mut items = vm.items(r);
    let host = &vm.host;
    let entry = items.pop().and_then(|e| str_bytes_of(e).map(<[u8]>::to_vec));
    let mut forms = Vec::with_capacity(items.len());
    let mut body = Vec::new();
    for d in items {
        let d = form(host, b, d, Mode::Code);
        let def = match names_node(b, d) {
            Some(n) => {
                let names = renames(b, n);
                let kept = b.items(d.payload())[..3].to_vec();
                kept.into_iter().map(|x| rename(b, x, &names)).collect()
            }
            None => b.items(d.payload()).to_vec(),
        };
        let target = def.get(1).and_then(|&sig| b.list(sig)?.first().copied());
        if target.and_then(|t| b.sym(t).map(str::as_bytes)) == entry.as_deref() {
            body = def[2..].to_vec();
        } else {
            forms.push(b.node_of(&def));
        }
    }
    forms.extend(body);
    b.node_of(&forms)
}
