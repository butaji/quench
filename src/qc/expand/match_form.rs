//! Pure structural `match`: desugars `(match expr (pat body) ...)` into core `let`/`if`/`=`/`get`/`kind`.
//! A clause matches only when every clause is a 2-element list `(pat body)`, leaving ordinary calls
//! such as `(match pat arg env)` untouched.

use crate::block::{Blocks, Ref};

/// Lowers `(match expr (pat body) ...)` forms throughout `e`.
pub fn lower(b: &mut Blocks, e: Ref, next: &mut usize) -> Ref {
    let Some(n) = b.list(e).map(<[Ref]>::len) else { return e };
    if b.quoted(e).is_some() {
        return e;
    }
    let mut out: Option<Vec<Ref>> = None;
    for i in 0..n {
        let item = b.list(e).expect("a node")[i];
        let new = lower(b, item, next);
        match &mut out {
            Some(v) => v.push(new),
            None if new != item => {
                let mut v = b.list(e).expect("a node")[..i].to_vec();
                v.push(new);
                out = Some(v);
            }
            None => {}
        }
    }
    let items: Vec<Ref> = match out {
        Some(v) => v,
        None => b.list(e).expect("a node").to_vec(),
    };
    desugar(b, &items, next).unwrap_or_else(|| if items.iter().copied().eq(b.list(e).expect("a node").iter().copied()) { e } else { b.node_of(&items) })
}

fn is_clause(b: &Blocks, r: Ref) -> bool {
    b.list(r).is_some_and(|xs| xs.len() == 2)
}

fn desugar(b: &mut Blocks, items: &[Ref], next: &mut usize) -> Option<Ref> {
    let [head, scrut, clauses @ ..] = items else { return None };
    if b.sym(*head) != Some("match") || clauses.is_empty() || !clauses.iter().all(|&c| is_clause(b, c)) {
        return None;
    }
    let tmp = b.symbol(format!("__m{next}").as_bytes());
    *next += 1;
    let body = build_clauses(b, tmp, clauses);
    let binding = b.node_of(&[tmp, *scrut]);
    let bindings = b.node_of(&[binding]);
    let s_let = b.symbol(b"let");
    Some(b.node_of(&[s_let, bindings, body]))
}

fn build_clauses(b: &mut Blocks, tmp: Ref, clauses: &[Ref]) -> Ref {
    let Some((&clause, rest)) = clauses.split_first() else {
        return b.symbol(b"nil");
    };
    let [pat, body] = b.list(clause).expect("2-element clause") else { unreachable!() };
    let (pat, body) = (*pat, *body);
    if b.sym(pat) == Some("_") {
        return body;
    }
    let fallback = build_clauses(b, tmp, rest);
    let (cond, binds) = compile_pat(b, tmp, pat);
    let then_branch = wrap_binds(b, &binds, body);
    let s_if = b.symbol(b"if");
    b.node_of(&[s_if, cond, then_branch, fallback])
}

fn compile_pat(b: &mut Blocks, tmp: Ref, pat: Ref) -> (Ref, Vec<(Ref, Ref)>) {
    if let Some(items) = b.list(pat).map(<[Ref]>::to_vec)
        && b.quoted(pat).is_none()
        && let Some((&tag, fields)) = items.split_first()
    {
        let s_and = b.symbol(b"and");
        let s_eq = b.symbol(b"=");
        let s_kind = b.symbol(b"kind");
        let s_get = b.symbol(b"get");
        let s_table = b.string(b"table");
        let kind_of = b.node_of(&[s_kind, tmp]);
        let is_tbl = b.node_of(&[s_eq, kind_of, s_table]);
        let one = b.int(1);
        let tag_lit = match b.sym(tag).map(|s| s.as_bytes().to_vec()) {
            Some(bytes) => b.string(&bytes),
            None => tag,
        };
        let head = b.node_of(&[s_get, tmp, one]);
        let tag_eq = b.node_of(&[s_eq, head, tag_lit]);
        let cond = b.node_of(&[s_and, is_tbl, tag_eq]);
        let mut binds = Vec::new();
        for (idx, &f) in fields.iter().enumerate() {
            if b.sym(f).is_some_and(|name| name != "_") {
                let pos = b.int(idx as i64 + 2);
                binds.push((f, b.node_of(&[s_get, tmp, pos])));
            }
        }
        (cond, binds)
    } else {
        let s_eq = b.symbol(b"=");
        (b.node_of(&[s_eq, tmp, pat]), Vec::new())
    }
}

fn wrap_binds(b: &mut Blocks, binds: &[(Ref, Ref)], body: Ref) -> Ref {
    if binds.is_empty() {
        return body;
    }
    let pairs: Vec<Ref> = binds.iter().map(|&(name, expr)| b.node_of(&[name, expr])).collect();
    let bindings = b.node_of(&pairs);
    let s_let = b.symbol(b"let");
    b.node_of(&[s_let, bindings, body])
}
