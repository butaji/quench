//! Which top-level functions return exactly one value on every path: no multi-valued `return`
//! or `return*`, and every call they make is to an operator, a primitive or another such
//! function (a dynamic call may return any number). A native over one never touches the
//! program's multiple values (`rt::Results`).

use std::collections::{HashMap, HashSet};

use ql::block::{Blocks, Head, Ref};
use ql::op::{BINARY, UNARY, comparison, lookup};
use crate::dev::codegen::facts::defined_fn;

/// The forms that call nothing themselves (their operands are walked), besides the operators.
const QUIET: &[&str] = &[
    "quote", "define", "defnative", "fn", "let", "if", "cond", "and", "or", "do", "set!", "while", "for", "forin", "break", "label", "goto", "at",
    "let-values", "set-values!", "nargs", "get-va", "...", "get", "put!", "list", "list*", "table", "..", "return",
];

/// The forms that call nothing themselves: `QUIET`, and the operators.
fn quiet(s: &str) -> bool {
    let h = Head::named(s);
    QUIET.contains(&s) || h.and_then(|h| lookup(BINARY, h).or_else(|| lookup(UNARY, h))).is_some() || h.and_then(comparison).is_some()
}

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
    let Some((h, args)) = b.form(e) else { return false };
    let all = |es: &[Ref]| es.iter().all(|&x| one(b, x, single, prims));
    match (h, args) {
        ("quote", _) => true,
        ("return", _) => args.len() == 1 && all(args),
        _ => binding(b, h, args, single, prims)
            .unwrap_or_else(|| (quiet(h) || prims.contains_key(h) || single.contains(h)) && all(args)),
    }
}

/// A binding form read by its structure: only its expressions are walked (names, parameters and
/// clauses are not calls). `None` for any other form.
fn binding(b: &Blocks, h: &str, args: &[Ref], single: &HashSet<String>, prims: &HashMap<String, String>) -> Option<bool> {
    let all = |es: &[Ref]| es.iter().all(|&x| one(b, x, single, prims));
    let lists = |es: &[Ref], from: usize| es.iter().all(|&x| b.list(x).is_some_and(|p| p.get(from..).is_none_or(all)));
    let (first, body) = args.split_first()?;
    Some(match (h, b.list(*first)) {
        ("let", Some(bs)) => lists(bs, 1) && all(body),
        ("cond", _) => lists(args, 0),
        ("fn" | "for" | "forin", _) => all(body) && header(b, args, single, prims),
        ("define" | "defnative", Some(_)) => all(body),
        ("let-values", Some(bs)) => bs.get(1).is_none_or(|&x| one(b, x, single, prims)) && all(body),
        ("set-values!", _) if body.len() == 1 => one(b, body[0], single, prims),
        _ => return None,
    })
}

/// A `for`/`forin` header's expressions (a `fn`'s parameters have none).
fn header(b: &Blocks, args: &[Ref], single: &HashSet<String>, prims: &HashMap<String, String>) -> bool {
    match args.first().and_then(|&h| b.list(h)) {
        Some(h) => h.iter().skip(1).all(|&x| one(b, x, single, prims)),
        None => true,
    }
}
