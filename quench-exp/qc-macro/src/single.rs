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
    let ok = match items.split_first() {
        Some((Tree::Sym(h), _)) if h == "quote" => return true,
        Some((Tree::Sym(h), args)) if h == "return" => args.len() == 1,
        Some((Tree::Sym(h), _)) => QUIET.contains(&h.as_str()) || prims.contains_key(h) || single.contains(h),
        _ => false,
    };
    ok && items.iter().all(|i| one(i, single, prims))
}
