//! Fractal pure syntactic sugar lowered before `unique::lower`, keeping the core language tiny
//! and every enrichment 100% pure functional:
//! - `(match expr (pat body...) ...)` — fractal nested structural pattern match (leaves ordinary calls untouched)
//! - `(let ((pat expr) ...) body...)` — positional vector destructuring with `_` wildcards
//! - `(let* ((pat expr) ...) body...)` — sequential bindings (composes fractally with destructuring `let`)
//! - `(let name ((x init) ...) body...)` — named `let` tail-recursive loops
//! - `(each (x list) body...)` / `(each (i x list) body...)` — native `for` loop over list items
//! - `(record k1 v1 ...)` — table-literal builder lowered to in-place `put!` by `unique::lower`
//! - `(-> x step...)` / `(->> x step...)` — thread-first / thread-last pipes
//! - `(when c body...)` / `(unless c body...)` — one-armed conditionals
//! - `(cond (c body...) ... (else body...))` — nested `if`s

use crate::block::{Blocks, Head, Ref};

fn str_lit(b: &mut Blocks, bytes: &[u8]) -> Ref {
    let s = b.string(bytes);
    b.node_of(&[Ref::head(Head::Quote), s])
}

/// Lowers all pure syntactic sugar forms bottom-up throughout `e`, re-lowering expanded forms so
/// every form composes fractally inside every other form.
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
    let changed = out.is_some();
    let items: Vec<Ref> = match out {
        Some(v) => v,
        None => b.list(e).expect("a node").to_vec(),
    };
    if let Some(expanded) = desugar(b, &items, next) {
        return lower(b, expanded, next);
    }
    if changed { b.node_of(&items) } else { e }
}

fn desugar(b: &mut Blocks, items: &[Ref], next: &mut usize) -> Option<Ref> {
    let head = b.sym(*items.first()?)?;
    match head {
        "match" => desugar_match(b, items, next),
        "let" => desugar_let(b, items, next),
        "let*" => desugar_let_star(b, items),
        "each" => desugar_each(b, items, next),
        "record" => desugar_record(b, items),
        "->" => desugar_thread(b, items, true),
        "->>" => desugar_thread(b, items, false),
        "when" => desugar_when(b, items, false),
        "unless" => desugar_when(b, items, true),
        "cond" => desugar_cond(b, items),
        _ => None,
    }
}

fn wrap_body(b: &mut Blocks, body: &[Ref]) -> Ref {
    match body {
        [] => b.symbol(b"nil"),
        [only] => *only,
        many => {
            let mut v = Vec::with_capacity(many.len() + 1);
            v.push(b.symbol(b"do"));
            v.extend_from_slice(many);
            b.node_of(&v)
        }
    }
}

/// `(cond clauses...)` as nested `if`s: the first clause whose test holds gives its body (nil when
/// it has none), and no clause holding gives nil.
fn desugar_cond(b: &mut Blocks, items: &[Ref]) -> Option<Ref> {
    let mut acc: Option<Ref> = None;
    for &clause in items[1..].iter().rev() {
        let parts = b.list(clause)?.to_vec();
        let (&test, body) = parts.split_first()?;
        let then = wrap_body(b, body);
        acc = if b.sym(test) == Some("else") {
            Some(then)
        } else {
            let s_if = b.symbol(b"if");
            let mut v = vec![s_if, test, then];
            v.extend(acc);
            Some(b.node_of(&v))
        };
    }
    Some(acc.unwrap_or_else(|| b.symbol(b"nil")))
}

fn desugar_when(b: &mut Blocks, items: &[Ref], negate: bool) -> Option<Ref> {
    let [_, cond, body @ ..] = items else { return None };
    let test = if negate {
        let s_not = b.symbol(b"not");
        b.node_of(&[s_not, *cond])
    } else {
        *cond
    };
    let then = wrap_body(b, body);
    let s_if = b.symbol(b"if");
    Some(b.node_of(&[s_if, test, then]))
}

fn desugar_record(b: &mut Blocks, items: &[Ref]) -> Option<Ref> {
    let kvs = &items[1..];
    if !kvs.len().is_multiple_of(2) {
        return None;
    }
    let s_table = b.symbol(b"table");
    let mut acc = b.node_of(&[s_table]);
    for pair in kvs.as_chunks::<2>().0 {
        let s_assoc = b.symbol(b"assoc");
        acc = b.node_of(&[s_assoc, acc, pair[0], pair[1]]);
    }
    Some(acc)
}

fn desugar_thread(b: &mut Blocks, items: &[Ref], first: bool) -> Option<Ref> {
    let [_, init, steps @ ..] = items else { return None };
    let mut acc = *init;
    for &step in steps {
        acc = match b.list(step).map(<[Ref]>::to_vec) {
            Some(parts) if b.quoted(step).is_none() && !parts.is_empty() => {
                let mut v = Vec::with_capacity(parts.len() + 1);
                if first {
                    v.push(parts[0]);
                    v.push(acc);
                    v.extend_from_slice(&parts[1..]);
                } else {
                    v.extend_from_slice(&parts);
                    v.push(acc);
                }
                b.node_of(&v)
            }
            _ => b.node_of(&[step, acc]),
        };
    }
    Some(acc)
}

fn is_binding_list(b: &Blocks, r: Ref) -> bool {
    b.list(r).is_some_and(|xs| xs.iter().all(|&p| b.list(p).is_some_and(|kv| kv.len() == 2)))
}

fn desugar_let(b: &mut Blocks, items: &[Ref], next: &mut usize) -> Option<Ref> {
    // Named let: `(let loop ((x e) ...) body...)`
    if let [_, name, binds_ref, body @ ..] = items
        && b.sym(*name).is_some()
        && is_binding_list(b, *binds_ref)
        && !body.is_empty()
    {
        return Some(desugar_named_let(b, *name, *binds_ref, body));
    }
    // Destructuring let: `(let (((a _ c) expr) ...) body...)`
    let [_, binds_ref, body @ ..] = items else { return None };
    let binds = b.list(*binds_ref)?.to_vec();
    if !binds.iter().any(|&p| b.list(p).is_some_and(|kv| kv.len() == 2 && b.list(kv[0]).is_some() && b.quoted(kv[0]).is_none())) {
        return None;
    }
    let mut flat = Vec::new();
    for pair in binds {
        let kv = b.list(pair)?.to_vec();
        if kv.len() != 2 {
            return None;
        }
        let (pat, expr) = (kv[0], kv[1]);
        if let Some(names) = b.list(pat).map(<[Ref]>::to_vec)
            && b.quoted(pat).is_none()
        {
            let tmp = b.symbol(format!("__d{next}").as_bytes());
            *next += 1;
            flat.push(b.node_of(&[tmp, expr]));
            for (idx, name) in names.into_iter().enumerate() {
                if b.sym(name).is_some_and(|s| s != "_") {
                    let s_get = b.symbol(b"get");
                    let pos = b.int(idx as i64 + 1);
                    let val = b.node_of(&[s_get, tmp, pos]);
                    flat.push(b.node_of(&[name, val]));
                }
            }
        } else {
            flat.push(pair);
        }
    }
    let flat_ref = b.node_of(&flat);
    let mut out = Vec::with_capacity(body.len() + 2);
    out.push(b.symbol(b"let"));
    out.push(flat_ref);
    out.extend_from_slice(body);
    Some(b.node_of(&out))
}

fn desugar_named_let(b: &mut Blocks, name: Ref, binds_ref: Ref, body: &[Ref]) -> Ref {
    let binds = b.list(binds_ref).expect("binding list").to_vec();
    let mut params = Vec::with_capacity(binds.len());
    let mut inits = Vec::with_capacity(binds.len() + 1);
    inits.push(name);
    for pair in binds {
        let kv = b.list(pair).expect("2-element binding");
        params.push(kv[0]);
        inits.push(kv[1]);
    }
    let params_ref = b.node_of(&params);
    let mut fn_form = Vec::with_capacity(body.len() + 2);
    fn_form.push(b.symbol(b"fn"));
    fn_form.push(params_ref);
    fn_form.extend_from_slice(body);
    let fn_ref = b.node_of(&fn_form);
    let rec_bind = b.node_of(&[name, fn_ref]);
    let rec_binds = b.node_of(&[rec_bind]);
    let call_ref = b.node_of(&inits);
    let s_letrec = b.symbol(b"letrec*");
    b.node_of(&[s_letrec, rec_binds, call_ref])
}

fn fresh(b: &mut Blocks, prefix: &str, next: &mut usize) -> Ref {
    let s = b.symbol(format!("{prefix}{next}").as_bytes());
    *next += 1;
    s
}

fn desugar_let_star(b: &mut Blocks, items: &[Ref]) -> Option<Ref> {
    let [_, binds_ref, body @ ..] = items else { return None };
    if !is_binding_list(b, *binds_ref) || body.is_empty() {
        return None;
    }
    let binds = b.list(*binds_ref)?.to_vec();
    let mut acc = wrap_body(b, body);
    for pair in binds.into_iter().rev() {
        let s_let = b.symbol(b"let");
        let one = b.node_of(&[pair]);
        acc = b.node_of(&[s_let, one, acc]);
    }
    Some(acc)
}

fn desugar_each(b: &mut Blocks, items: &[Ref], next: &mut usize) -> Option<Ref> {
    let [_, head_ref, body @ ..] = items else { return None };
    let head = b.list(*head_ref)?.to_vec();
    if body.is_empty() {
        return None;
    }
    let (idx, item, list_expr) = match head[..] {
        [x, xs] => (fresh(b, "__i", next), x, xs),
        [i, x, xs] => (i, x, xs),
        _ => return None,
    };
    let tmp = fresh(b, "__e", next);
    let one = b.int(1);
    let s_len = b.symbol(b"len");
    let s_get = b.symbol(b"get");
    let s_for = b.symbol(b"for");
    let s_let = b.symbol(b"let");
    let bound = b.node_of(&[s_len, tmp]);
    let elem = b.node_of(&[s_get, tmp, idx]);
    let inner_bind = b.node_of(&[item, elem]);
    let inner_binds = b.node_of(&[inner_bind]);
    let inner_body = wrap_body(b, body);
    let inner = b.node_of(&[s_let, inner_binds, inner_body]);
    let range = b.node_of(&[idx, one, bound]);
    let loop_form = b.node_of(&[s_for, range, inner]);
    let outer_bind = b.node_of(&[tmp, list_expr]);
    let outer_binds = b.node_of(&[outer_bind]);
    Some(b.node_of(&[s_let, outer_binds, loop_form]))
}

fn is_clause(b: &Blocks, r: Ref) -> bool {
    b.list(r).is_some_and(|xs| xs.len() >= 2)
}

fn desugar_match(b: &mut Blocks, items: &[Ref], next: &mut usize) -> Option<Ref> {
    let [_, scrut, clauses @ ..] = items else { return None };
    if clauses.is_empty() || !clauses.iter().all(|&c| is_clause(b, c)) {
        return None;
    }
    let tmp = fresh(b, "__m", next);
    let body = build_clauses(b, tmp, clauses, next);
    let binding = b.node_of(&[tmp, *scrut]);
    let bindings = b.node_of(&[binding]);
    let s_let = b.symbol(b"let");
    Some(b.node_of(&[s_let, bindings, body]))
}

fn build_clauses(b: &mut Blocks, tmp: Ref, clauses: &[Ref], next: &mut usize) -> Ref {
    let Some((&clause, rest)) = clauses.split_first() else {
        return b.symbol(b"nil");
    };
    let parts = b.list(clause).expect("clause").to_vec();
    let (pat, body) = (parts[0], wrap_body(b, &parts[1..]));
    if matches!(b.sym(pat), Some("_" | "else")) {
        return body;
    }
    let fallback = build_clauses(b, tmp, rest, next);
    let (cond, binds) = compile_pat(b, tmp, pat, next);
    let then_branch = wrap_binds(b, &binds, body);
    let s_if = b.symbol(b"if");
    b.node_of(&[s_if, cond, then_branch, fallback])
}

fn compile_or_pat(b: &mut Blocks, tmp: Ref, alts: &[Ref]) -> (Ref, Vec<(Ref, Ref)>) {
    let s_eq = b.symbol(b"=");
    let s_or = b.symbol(b"or");
    let mut tests = Vec::with_capacity(alts.len() + 1);
    tests.push(s_or);
    for &alt in alts {
        tests.push(b.node_of(&[s_eq, tmp, alt]));
    }
    (b.node_of(&tests), Vec::new())
}

fn compile_pat(b: &mut Blocks, tmp: Ref, pat: Ref, next: &mut usize) -> (Ref, Vec<(Ref, Ref)>) {
    if let Some(items) = b.list(pat).map(<[Ref]>::to_vec)
        && b.quoted(pat).is_none()
        && let Some((&tag, fields)) = items.split_first()
    {
        if b.sym(tag) == Some("or") && !fields.is_empty() {
            return compile_or_pat(b, tmp, fields);
        }
        let (s_and, s_eq, s_kind, s_get) = (b.symbol(b"and"), b.symbol(b"="), b.symbol(b"kind"), b.symbol(b"get"));
        let s_table = str_lit(b, b"table");
        let kind_of = b.node_of(&[s_kind, tmp]);
        let is_tbl = b.node_of(&[s_eq, kind_of, s_table]);
        let one = b.int(1);
        let tag_lit = match b.sym(tag).map(|s| s.as_bytes().to_vec()) {
            Some(bytes) => str_lit(b, &bytes),
            None => tag,
        };
        let head = b.node_of(&[s_get, tmp, one]);
        let tag_eq = b.node_of(&[s_eq, head, tag_lit]);
        let mut cond = b.node_of(&[s_and, is_tbl, tag_eq]);
        let mut binds = Vec::new();
        for (idx, &f) in fields.iter().enumerate() {
            if b.sym(f) == Some("_") {
                continue;
            }
            let pos = b.int(idx as i64 + 2);
            let slot = b.node_of(&[s_get, tmp, pos]);
            if b.sym(f).is_some() {
                binds.push((f, slot));
            } else {
                let sub = fresh(b, "__m", next);
                let (sub_cond, sub_binds) = compile_pat(b, sub, f, next);
                let s_let = b.symbol(b"let");
                let sb = b.node_of(&[sub, slot]);
                let sbs = b.node_of(&[sb]);
                let guarded = b.node_of(&[s_let, sbs, sub_cond]);
                cond = b.node_of(&[s_and, cond, guarded]);
                if !sub_binds.is_empty() {
                    binds.push((sub, slot));
                    binds.extend(sub_binds);
                }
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
