//! Which top-level functions return exactly one value on every path: no multi-valued `return`
//! or `return*`, and every call they make is to an operator, a primitive or another such
//! function (a dynamic call may return any number). A native over one never touches the
//! program's multiple values (`rt::Results`).

use std::collections::{HashMap, HashSet};

use crate::facts::defined_fn;
use crate::tree::Tree;

/// The forms that call nothing themselves (their operands are walked).
const QUIET: &[&str] = &[
    "quote", "define", "fn", "let", "if", "cond", "and", "or", "do", "set!", "while", "for", "forin", "break", "label", "goto", "at",
    "let-values", "set-values!", "nargs", "get-va", "...", "get", "put!", "list", "list*", "table", "len", "not", "..",
    "+", "-", "*", "/", "//", "%", "^", "&", "|", "~", "<<", ">>", "<", "<=", ">", ">=", "=", "return",
];

pub fn single_valued(forms: &[Tree], prims: &HashMap<String, String>) -> HashSet<String> {
    let fns: Vec<(&str, &[Tree])> = forms.iter().filter_map(defined_fn).map(|(n, _, b)| (n, b)).collect();
    let mut single: HashSet<String> = fns.iter().map(|(n, _)| n.to_string()).collect();
    loop {
        let before = single.len();
        for &(name, body) in &fns {
            if !body.iter().all(|f| one(f, &single, prims)) {
                single.remove(name);
            }
        }
        if single.len() == before {
            return single;
        }
    }
}

fn one(e: &Tree, single: &HashSet<String>, prims: &HashMap<String, String>) -> bool {
    let Tree::List(items) = e else { return true };
    let all = |es: &[Tree]| es.iter().all(|x| one(x, single, prims));
    // The parts of a binding form that are expressions (names, parameters and clauses are not).
    let lists = |es: &[Tree], from: usize| es.iter().all(|x| matches!(x, Tree::List(p) if p.get(from..).is_none_or(all)));
    let Some((Tree::Sym(h), args)) = items.split_first() else { return false };
    match (h.as_str(), args) {
        ("quote", _) => true,
        ("return", _) => args.len() == 1 && all(args),
        ("let", [Tree::List(bs), body @ ..]) => lists(bs, 1) && all(body),
        ("cond", clauses) => lists(clauses, 0),
        ("fn", [_, body @ ..]) | ("for" | "forin", [_, body @ ..]) => all(body) && header(args, single, prims),
        ("define", [Tree::List(_), body @ ..]) => all(body),
        ("let-values", [Tree::List(b), body @ ..]) => b.get(1).is_none_or(|x| one(x, single, prims)) && all(body),
        ("set-values!", [_, x]) => one(x, single, prims),
        _ => (QUIET.contains(&h.as_str()) || prims.contains_key(h) || single.contains(h)) && all(args),
    }
}

/// A `for`/`forin` header's expressions (a `fn`'s parameters have none).
fn header(args: &[Tree], single: &HashSet<String>, prims: &HashMap<String, String>) -> bool {
    match args.first() {
        Some(Tree::List(h)) => h.iter().skip(1).all(|x| one(x, single, prims)),
        _ => true,
    }
}
