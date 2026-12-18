//! Which top-level functions return exactly one value on every path: no multi-valued `return`
//! or `return*`, and every call they make is to an operator, a primitive or another such
//! function (a dynamic call may return any number). A native over one never touches the
//! program's multiple values (`rt::Results`).

use std::collections::{HashMap, HashSet};

use crate::block::{Blocks, Ref};
use crate::facts::defined_fn;

/// The forms that call nothing themselves (their operands are walked).
const QUIET: &[&str] = &[
    "quote", "define", "fn", "let", "if", "cond", "and", "or", "do", "set!", "while", "for", "forin", "break", "label", "goto", "at",
    "let-values", "set-values!", "nargs", "get-va", "...", "get", "put!", "list", "list*", "table", "len", "not", "..",
    "+", "-", "*", "/", "//", "%", "^", "&", "|", "~", "<<", ">>", "<", "<=", ">", ">=", "=", "return",
];

pub fn single_valued(b: &Blocks, forms: &[Ref], prims: &HashMap<String, String>) -> HashSet<String> {
    let fns: Vec<(&str, &[Ref])> = forms.iter().filter_map(|&f| defined_fn(b, f)).map(|(n, _, body)| (n, body)).collect();
    let mut single: HashSet<String> = fns.iter().map(|(n, _)| n.to_string()).collect();
    loop {
        let before = single.len();
        for &(name, body) in &fns {
            if !body.iter().all(|&f| one(b, f, &single, prims)) {
                single.remove(name);
            }
        }
        if single.len() == before {
            return single;
        }
    }
}

fn one(b: &Blocks, e: Ref, single: &HashSet<String>, prims: &HashMap<String, String>) -> bool {
    if b.list(e).is_none() {
        return true;
    }
    let all = |es: &[Ref]| es.iter().all(|&x| one(b, x, single, prims));
    // The parts of a binding form that are expressions (names, parameters and clauses are not).
    let lists = |es: &[Ref], from: usize| es.iter().all(|&x| b.list(x).is_some_and(|p| p.get(from..).is_none_or(all)));
    let Some((h, args)) = b.form(e) else { return false };
    match (h, args) {
        ("quote", _) => true,
        ("return", _) => args.len() == 1 && all(args),
        ("let", [bs, body @ ..]) if b.list(*bs).is_some() => lists(b.list(*bs).unwrap_or_default(), 1) && all(body),
        ("cond", clauses) => lists(clauses, 0),
        ("fn" | "for" | "forin", [_, body @ ..]) => all(body) && header(b, args, single, prims),
        ("define", [sig, body @ ..]) if b.list(*sig).is_some() => all(body),
        ("let-values", [bs, body @ ..]) if b.list(*bs).is_some() => {
            b.list(*bs).unwrap_or_default().get(1).is_none_or(|&x| one(b, x, single, prims)) && all(body)
        }
        ("set-values!", &[_, x]) => one(b, x, single, prims),
        _ => (QUIET.contains(&h) || prims.contains_key(h) || single.contains(h)) && all(args),
    }
}

/// A `for`/`forin` header's expressions (a `fn`'s parameters have none).
fn header(b: &Blocks, args: &[Ref], single: &HashSet<String>, prims: &HashMap<String, String>) -> bool {
    match args.first().and_then(|&h| b.list(h)) {
        Some(h) => h.iter().skip(1).all(|&x| one(b, x, single, prims)),
        None => true,
    }
}
