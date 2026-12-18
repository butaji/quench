//! The effect discipline (imperative edge, functional core): an operation whose name ends in `!`
//! writes (`put!`, `set!`, `depend!`, I/O) and the forms that allocate (`list`, `list*`, `table`, a
//! `fn` value) allocate; both are edge effects. A function that has one, or calls an edge
//! function, is an edge function and must be declared so: `(edge (define ...)...)`. A core
//! function's calls can then be folded freely. `set!` of the function's own uncaptured local is not
//! an effect: no one else can observe it. Top-level forms are the program's edge.

use std::collections::HashSet;

use super::{R, head};
use crate::tree::Tree;

/// The marker of an edge operation's name.
const EDGE_SUFFIX: char = '!';
/// The forms that allocate.
const ALLOCATING: &[&str] = &["list", "list*", "table", "fn"];
/// The declaration of edge functions.
pub const EDGE: &str = "edge";

/// A top-level function definition: its name, parameters and body.
fn defined_fn(f: &Tree) -> Option<(&str, &[Tree], &[Tree])> {
    match head(f)? {
        ("define", [Tree::List(sig), body @ ..]) => match sig.split_first() {
            Some((Tree::Sym(n), params)) => Some((n, params, body)),
            _ => None,
        },
        ("define", [Tree::Sym(n), v]) => match head(v)? {
            ("fn", [Tree::List(params), body @ ..]) => Some((n, params, body)),
            _ => None,
        },
        _ => None,
    }
}

/// Checks that every core function of the program (`forms`, `edge` declarations as `(edge f...)`)
/// is free of edge effects. Returns the program with the declarations unwrapped and the number of
/// edge functions.
pub fn check(forms: Vec<Tree>) -> R<(Vec<Tree>, usize)> {
    let mut edge = HashSet::new();
    let mut out = Vec::new();
    let mut core = Vec::new();
    for f in forms {
        match head(&f) {
            Some((EDGE, defs)) => {
                for d in defs {
                    edge.extend(defined_fn(d).map(|(n, _, _)| n.to_string()));
                    out.push(d.clone());
                }
            }
            _ => {
                core.push(out.len());
                out.push(f);
            }
        }
    }
    for &i in &core {
        if let Some((name, params, body)) = defined_fn(&out[i]) {
            let locals: Vec<&str> = params.iter().filter_map(|p| if let Tree::Sym(s) = p { Some(s.as_str()) } else { None }).collect();
            if let Some(why) = body.iter().find_map(|b| effect(b, &edge, &locals)) {
                return Err(format!("qc: core function {name} {why}: declare it (edge ...)"));
            }
        }
    }
    Ok((out, edge.len()))
}

/// The first edge effect in `e`, described.
fn effect(e: &Tree, edge: &HashSet<String>, locals: &[&str]) -> Option<String> {
    let Tree::List(items) = e else { return None };
    match head(e) {
        Some(("quote", _)) => return None,
        Some(("set!", [Tree::Sym(n), v])) if locals.contains(&n.as_str()) => return effect(v, edge, locals),
        Some(("let", [Tree::List(bs), body @ ..])) => {
            let mut inner = locals.to_vec();
            let names = bs.iter().filter_map(|b| match b {
                Tree::List(p) => p.first(),
                _ => None,
            });
            inner.extend(names.filter_map(|n| if let Tree::Sym(s) = n { Some(s.as_str()) } else { None }));
            let inits = bs.iter().filter_map(|b| if let Tree::List(p) = b { p.get(1) } else { None });
            return inits.chain(body).find_map(|x| effect(x, edge, &inner));
        }
        Some((h, _)) if h.ends_with(EDGE_SUFFIX) => return Some(format!("writes with {h}")),
        Some((h, _)) if ALLOCATING.contains(&h) => return Some(format!("allocates with {h}")),
        Some((h, _)) if edge.contains(h) => return Some(format!("calls edge function {h}")),
        _ => {}
    }
    items.iter().find_map(|x| effect(x, edge, locals))
}

/// The program's functions that are edge by their bodies (a fixpoint over calls) and its function
/// count: how much of an undeclared program is edge.
pub fn census(forms: &[Tree]) -> (usize, usize) {
    let fns: Vec<_> = forms.iter().filter_map(defined_fn).collect();
    let mut edge = HashSet::new();
    loop {
        let before = edge.len();
        for &(name, params, body) in &fns {
            let locals: Vec<&str> = params.iter().filter_map(|p| if let Tree::Sym(s) = p { Some(s.as_str()) } else { None }).collect();
            if body.iter().any(|b| effect(b, &edge, &locals).is_some()) {
                edge.insert(name.to_string());
            }
        }
        if edge.len() == before {
            return (edge.len(), fns.len());
        }
    }
}
