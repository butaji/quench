//! The effect discipline (imperative edge, functional core): an operation whose name ends in `!`
//! writes (`put!`, `set!`, `depend!`, I/O) and the forms that allocate (`list`, `list*`, `table`, a
//! `fn` value) allocate; both are edge effects. A function that has one, or calls an edge
//! function, is an edge function and must be declared so: `(edge (define ...)...)`. A core
//! function's calls can then be folded freely. `set!` of the function's own uncaptured local is not
//! an effect: no one else can observe it. Top-level forms are the program's edge.

use std::collections::HashSet;

use super::R;
use crate::block::{Blocks, Head, Ref};

/// The marker of an edge operation's name.
const EDGE_SUFFIX: char = '!';
/// The forms that allocate.
const ALLOCATING: &[&str] = &["list", "list*", "table", "fn"];

/// A top-level function definition: its name, parameters and body.
fn defined_fn(b: &Blocks, f: Ref) -> Option<(&str, &[Ref], &[Ref])> {
    let (head, args) = b.list(f)?.split_first()?;
    if *head != Ref::head(Head::Define) {
        return None;
    }
    match *args {
        [sig, ref body @ ..] if b.list(sig).is_some() => {
            let (&n, params) = b.list(sig)?.split_first()?;
            Some((b.sym(n)?, params, body))
        }
        [n, v] => match b.list(v)?.split_first()? {
            (&h, &[params, ref body @ ..]) if h == Ref::head(Head::Fn) => Some((b.sym(n)?, b.list(params)?, body)),
            _ => None,
        },
        _ => None,
    }
}

/// The parameters' names.
fn names<'b>(b: &'b Blocks, params: &[Ref]) -> Vec<&'b str> {
    params.iter().filter_map(|&p| b.sym(p)).collect()
}

/// Checks that every core function of the program (`forms`, `edge` declarations as `(edge f...)`)
/// is free of edge effects. Returns the program with the declarations unwrapped and the number of
/// edge functions.
pub fn check(b: &Blocks, forms: Vec<Ref>) -> R<(Vec<Ref>, usize)> {
    let mut edge = HashSet::new();
    let mut out = Vec::new();
    let mut core = Vec::new();
    for f in forms {
        match b.list(f).and_then(|items| items.split_first()) {
            Some((&h, defs)) if h == Ref::head(Head::Edge) => {
                for &d in defs {
                    edge.extend(defined_fn(b, d).map(|(n, _, _)| n.to_string()));
                    out.push(d);
                }
            }
            _ => {
                core.push(out.len());
                out.push(f);
            }
        }
    }
    for &i in &core {
        if let Some((name, params, body)) = defined_fn(b, out[i]) {
            let locals = names(b, params);
            if let Some(why) = body.iter().find_map(|&e| effect(b, e, &edge, &locals)) {
                return Err(format!("qc: core function {name} {why}: declare it (edge ...)"));
            }
        }
    }
    Ok((out, edge.len()))
}

/// The first edge effect in `e`, described.
fn effect(b: &Blocks, e: Ref, edge: &HashSet<String>, locals: &[&str]) -> Option<String> {
    let items = b.list(e)?;
    match b.form(e) {
        Some(("quote", _)) => return None,
        Some(("set!", &[n, v])) if b.sym(n).is_some_and(|n| locals.contains(&n)) => return effect(b, v, edge, locals),
        Some(("let", &[bs, ref body @ ..])) if b.list(bs).is_some() => return let_effect(b, b.list(bs).unwrap_or_default(), body, edge, locals),
        Some((h, _)) if h.ends_with(EDGE_SUFFIX) => return Some(format!("writes with {h}")),
        Some((h, _)) if ALLOCATING.contains(&h) => return Some(format!("allocates with {h}")),
        Some((h, _)) if edge.contains(h) => return Some(format!("calls edge function {h}")),
        _ => {}
    }
    items.iter().find_map(|&x| effect(b, x, edge, locals))
}

/// The first edge effect of a `let`: its inits and body, its names local.
fn let_effect(b: &Blocks, bindings: &[Ref], body: &[Ref], edge: &HashSet<String>, locals: &[&str]) -> Option<String> {
    let pairs: Vec<&[Ref]> = bindings.iter().filter_map(|&x| b.list(x)).collect();
    let mut inner = locals.to_vec();
    inner.extend(pairs.iter().filter_map(|p| b.sym(*p.first()?)));
    let inits = pairs.iter().filter_map(|p| p.get(1).copied());
    inits.chain(body.iter().copied()).find_map(|x| effect(b, x, edge, &inner))
}

/// The program's functions that are edge by their bodies (a fixpoint over calls) and its function
/// count: how much of an undeclared program is edge.
pub fn census(b: &Blocks, forms: &[Ref]) -> (usize, usize) {
    let fns: Vec<_> = forms.iter().filter_map(|&f| defined_fn(b, f)).collect();
    let mut edge = HashSet::new();
    loop {
        let before = edge.len();
        for &(name, params, body) in &fns {
            let locals = names(b, params);
            if body.iter().any(|&e| effect(b, e, &edge, &locals).is_some()) {
                edge.insert(name.to_string());
            }
        }
        if edge.len() == before {
            return (edge.len(), fns.len());
        }
    }
}
