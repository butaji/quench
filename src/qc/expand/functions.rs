//! The functions the uniqueness pass types: each a name bound exactly once (`once.rs`), and never
//! by a parameter or a local, to a `fn` of plain parameters. Written by hand it is a
//! `(define (f params...) body...)`; the generated compilers emit `(set! f (fn (params...)
//! body...))` in their entry's body; a `letrec*` binds `(f (fn ...))`. All three are one function
//! to the pass, so the generated compilers' output updates in place where the code they were made
//! from does. A global's two entries are set side by side, so a rerun of the code that sets them
//! replaces both.

use std::collections::{HashMap, HashSet};

use crate::block::{Blocks, Head, Kind, Ref};
use super::once;

/// How a function's name is bound to it.
#[derive(Clone, Copy)]
pub enum Binder {
    Define,
    Set,
    Letrec,
}

pub struct Function {
    pub binder: Binder,
    pub params: Vec<Ref>,
    pub body: Vec<Ref>,
}

fn made(binder: Binder, name: Ref, params: &[Ref], body: &[Ref]) -> Option<(Ref, Function)> {
    let plain = |p: &Ref| p.kind() == Kind::Sym && *p != Ref::head(Head::Ellipsis);
    (name.kind() == Kind::Sym && params.iter().all(plain)).then(|| (name, Function { binder, params: params.to_vec(), body: body.to_vec() }))
}

/// The function a binding of `name` to `value` makes, when `value` is `(fn (params...) body...)`.
pub fn bound(b: &Blocks, binder: Binder, name: Ref, value: Ref) -> Option<(Ref, Function)> {
    let (Head::Fn, [ps, body @ ..]) = b.head_form(value)? else { return None };
    made(binder, name, b.list(*ps)?, body)
}

/// The function a `(define (f params...) body...)` or a `(set! f (fn ...))` makes.
pub fn defined(b: &Blocks, f: Ref) -> Option<(Ref, Function)> {
    match b.head_form(f)? {
        (Head::Define, [sig, body @ ..]) => {
            let (&name, params) = b.list(*sig)?.split_first()?;
            made(Binder::Define, name, params, body)
        }
        (Head::Set, [name, value]) => bound(b, Binder::Set, *name, *value),
        _ => None,
    }
}

/// The `(name init)` pairs of a `let` or `letrec*` binding list; a malformed binding is skipped.
pub fn bindings(b: &Blocks, bs: Ref) -> Vec<(Ref, Ref)> {
    b.list(bs).unwrap_or_default().iter().filter_map(|&x| match b.list(x)? {
        &[n, v] => Some((n, v)),
        _ => None,
    }).collect()
}

/// The program's functions, by name.
pub fn functions(b: &Blocks, forms: &[Ref]) -> HashMap<Ref, Function> {
    let once = once::bindings(b, forms);
    let (mut found, mut locals) = (Vec::new(), HashSet::new());
    forms.iter().for_each(|&f| walk(b, f, &mut found, &mut locals));
    let named_once = |n: &Ref| once.get(n) == Some(&1) && !locals.contains(n);
    found.into_iter().filter(|(n, _)| named_once(n)).collect()
}

/// The functions bound within `e`, and the names its parameters and locals bind.
fn walk(b: &Blocks, e: Ref, out: &mut Vec<(Ref, Function)>, locals: &mut HashSet<Ref>) {
    let Some(items) = b.list(e) else { return };
    if b.quoted(e).is_some() {
        return;
    }
    let names = |r: Ref| b.list(r).unwrap_or_default().to_vec();
    let firsts = |r: Ref| names(r).into_iter().filter_map(|x| b.list(x)?.first().copied()).collect::<Vec<_>>();
    match b.head_form(e) {
        Some((Head::Letrec, [bs, ..])) => out.extend(bindings(b, *bs).into_iter().filter_map(|(n, v)| bound(b, Binder::Letrec, n, v))),
        Some((Head::Fn | Head::ForIn, [ps, ..])) => locals.extend(names(*ps)),
        Some((Head::Define, [sig, ..])) => locals.extend(names(*sig).into_iter().skip(1)),
        Some((Head::Let, [bs, ..])) => locals.extend(firsts(*bs)),
        Some((Head::LetValues | Head::For, [binding, ..])) => locals.extend(b.list(*binding).and_then(|x| x.first().copied()).map_or_else(Vec::new, |n| b.list(n).map_or_else(|| vec![n], <[Ref]>::to_vec))),
        _ => {}
    }
    out.extend(defined(b, e));
    items.iter().for_each(|&i| walk(b, i, out, locals));
}
