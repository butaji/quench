//! Which residual definitions print natively. A body qualifies when a typing pass gives it type
//! `Int` over integer constants, parameters and `let` variables, `if`, the binary integer
//! operators, and calls of other qualifying definitions. The qualifying set is the greatest one
//! whose calls stay inside it, and it has no cross-definition cycle (a cycle would recurse on the
//! native stack where the closure printer runs tail calls in constant stack).

use rustc_hash::FxHashMap;

use crate::term::{Node, Store, Sym, T};

/// The type of a native expression: a 64-bit integer, or a comparison's truth value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ty {
    Int,
    Bool,
}

/// A residual definition: `(define name (fn params body))` with its function index.
pub struct Candidate {
    pub name: Sym,
    pub params: Vec<Sym>,
    pub body: T,
}

/// The names a body may call, with their arities.
type Callable = FxHashMap<Sym, usize>;

/// Indices of the candidates that print natively, in their order.
pub fn select(store: &Store, cands: &[Candidate]) -> Vec<usize> {
    let mut live: Vec<usize> = (0..cands.len()).collect();
    loop {
        let callable: Callable = live.iter().map(|&i| (cands[i].name, cands[i].params.len())).collect();
        let before = live.len();
        live.retain(|&i| well_typed(store, &callable, &cands[i]));
        if live.len() < before {
            continue;
        }
        match cycle(store, cands, &live) {
            Some(i) => live.retain(|&j| j != i),
            None => return live,
        }
    }
}

fn well_typed(store: &Store, callable: &Callable, cand: &Candidate) -> bool {
    let mut env: Vec<(Sym, Ty)> = cand.params.iter().map(|&p| (p, Ty::Int)).collect();
    check(store, callable, cand.body, &mut env) == Some(Ty::Int)
}

/// The type of `e` under `env` when it is native code; `None` when it is not.
fn check(store: &Store, callable: &Callable, e: T, env: &mut Vec<(Sym, Ty)>) -> Option<Ty> {
    match store.node(e) {
        Node::Int(_) => Some(Ty::Int),
        Node::Sym(s) => env.iter().rev().find(|(v, _)| v == s).map(|&(_, ty)| ty),
        Node::List(items) => check_form(store, callable, items, env),
        _ => None,
    }
}

fn check_form(store: &Store, callable: &Callable, items: &[T], env: &mut Vec<(Sym, Ty)>) -> Option<Ty> {
    let (&head, args) = items.split_first()?;
    let name = store.as_sym(head)?;
    let shadowed = env.iter().any(|(v, _)| *v == name);
    match store.name(name) {
        "if" if !shadowed => check_if(store, callable, args, env),
        "let" if !shadowed => check_let(store, callable, args, env),
        op if !shadowed && prim_type(op).is_some() => check_prim(store, callable, op, args, env),
        _ => check_call(store, callable, name, args, env),
    }
}

/// The binary integer operators, and the type each yields.
fn prim_type(op: &str) -> Option<Ty> {
    match op {
        "+" | "-" | "*" | "band" | "bor" | "shl" | "shr" => Some(Ty::Int),
        "<" | "<=" | "eq" => Some(Ty::Bool),
        _ => None,
    }
}

fn check_if(store: &Store, callable: &Callable, args: &[T], env: &mut Vec<(Sym, Ty)>) -> Option<Ty> {
    let [cond, then, els] = args else { return None };
    check(store, callable, *cond, env)?;
    let ty = check(store, callable, *then, env)?;
    (check(store, callable, *els, env)? == ty).then_some(ty)
}

fn check_let(store: &Store, callable: &Callable, args: &[T], env: &mut Vec<(Sym, Ty)>) -> Option<Ty> {
    let [bindings, body] = args else { return None };
    let depth = env.len();
    let ty = bind_all(store, callable, *bindings, env).and_then(|()| check(store, callable, *body, env));
    env.truncate(depth);
    ty
}

/// Checks each `(name init)` in order, pushing the names: a later init sees the earlier ones.
fn bind_all(store: &Store, callable: &Callable, bindings: T, env: &mut Vec<(Sym, Ty)>) -> Option<()> {
    for &pair in store.items(bindings)? {
        let &[name, init] = store.items(pair)? else { return None };
        let ty = check(store, callable, init, env)?;
        env.push((store.as_sym(name)?, ty));
    }
    Some(())
}

fn check_prim(store: &Store, callable: &Callable, op: &str, args: &[T], env: &mut Vec<(Sym, Ty)>) -> Option<Ty> {
    let [a, b] = args else { return None };
    let ints = check(store, callable, *a, env) == Some(Ty::Int) && check(store, callable, *b, env) == Some(Ty::Int);
    ints.then(|| prim_type(op)).flatten()
}

fn check_call(store: &Store, callable: &Callable, name: Sym, args: &[T], env: &mut Vec<(Sym, Ty)>) -> Option<Ty> {
    let arity = *callable.get(&name)?;
    if arity != args.len() {
        return None;
    }
    args.iter().all(|&a| check(store, callable, a, env) == Some(Ty::Int)).then_some(Ty::Int)
}

/// The depth-first search's state of a definition.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mark {
    Open,
    Done,
}

/// A live definition on a cycle of calls between live definitions, if there is one. It is
/// dropped; `select` repeats until no cycle is left.
fn cycle(store: &Store, cands: &[Candidate], live: &[usize]) -> Option<usize> {
    let by_name: FxHashMap<Sym, usize> = live.iter().map(|&i| (cands[i].name, i)).collect();
    let mut edges: Vec<Vec<usize>> = vec![Vec::new(); cands.len()];
    for &i in live {
        let mut called = Vec::new();
        calls(store, cands[i].body, &by_name, &mut called);
        called.retain(|&j| j != i);
        edges[i] = called;
    }
    let mut marks = vec![Mark::Open; cands.len()];
    live.iter().find_map(|&start| dfs(&edges, start, &mut Vec::new(), &mut marks))
}

fn dfs(edges: &[Vec<usize>], at: usize, path: &mut Vec<usize>, marks: &mut [Mark]) -> Option<usize> {
    if let Some(pos) = path.iter().position(|&p| p == at) {
        return Some(path[pos]);
    }
    if marks[at] == Mark::Done {
        return None;
    }
    path.push(at);
    let found = edges[at].iter().find_map(|&next| dfs(edges, next, path, marks));
    path.pop();
    marks[at] = Mark::Done;
    found
}

/// The definitions (by index) a body names in call position.
fn calls(store: &Store, t: T, by_name: &FxHashMap<Sym, usize>, out: &mut Vec<usize>) {
    let Node::List(items) = store.node(t) else { return };
    if let Some(&i) = items.first().and_then(|&h| store.as_sym(h)).and_then(|s| by_name.get(&s)) {
        out.push(i);
    }
    for &item in items.iter() {
        calls(store, item, by_name, out);
    }
}
