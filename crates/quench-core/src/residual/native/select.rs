//! Which residual definitions print natively. A body is admitted when it is made of quoted atoms,
//! parameters and `let` variables, `if`, `reset`, calls of kernel rows that do not write the heap,
//! and calls of other definitions. A call of a definition that is not native, and a `shift`, are
//! deoptimization points: the call then reruns as closures, which is exact because native code
//! writes nothing. The qualifying set is the greatest one whose native calls stay inside it, with
//! no cross-definition cycle (a cycle would recurse on the native stack where the closure printer
//! runs tail calls in constant stack).

use rustc_hash::FxHashMap;

use crate::kernel::{self, Effect};
use crate::term::{Node, Store, Sym, T};

/// A printed function that may run natively: a residual definition `(define name (fn params
/// body))`, or a lifted closure (no name: nothing calls it by name, so it is a leaf). Its
/// parameters are the arguments and then the captured names.
pub struct Candidate {
    pub name: Option<Sym>,
    pub params: Vec<Sym>,
    pub body: T,
}

/// The names a body may call natively, with their arities.
type Callable = FxHashMap<Sym, usize>;

/// Indices of the candidates that print natively, in their order. `defined` holds every named
/// residual definition: a call of one that is not a candidate deoptimizes.
pub fn select(store: &Store, cands: &[Candidate], defined: &[Sym]) -> Vec<usize> {
    let mut live: Vec<usize> = (0..cands.len()).collect();
    loop {
        let callable: Callable = live.iter().filter_map(|&i| cands[i].name.map(|n| (n, cands[i].params.len()))).collect();
        let before = live.len();
        live.retain(|&i| admitted(store, &callable, defined, &cands[i]));
        if live.len() < before {
            continue;
        }
        match cycle(store, cands, &live) {
            Some(i) => live.retain(|&j| j != i),
            None => return live,
        }
    }
}

fn admitted(store: &Store, callable: &Callable, defined: &[Sym], cand: &Candidate) -> bool {
    let mut env: Vec<Sym> = cand.params.clone();
    check(store, callable, defined, cand.body, &mut env)
}

/// Whether `e` is native code under `env` (the names bound so far). An atom or `()` is a word.
fn check(store: &Store, callable: &Callable, defined: &[Sym], e: T, env: &mut Vec<Sym>) -> bool {
    match store.node(e) {
        Node::Sym(s) => env.contains(s) || is_truth(store, *s),
        Node::List(items) if !items.is_empty() => check_form(store, callable, defined, items, env),
        _ => true,
    }
}

fn is_truth(store: &Store, s: Sym) -> bool {
    matches!(store.name(s), "true" | "false")
}

fn check_form(store: &Store, callable: &Callable, defined: &[Sym], items: &[T], env: &mut Vec<Sym>) -> bool {
    let Some((&head, args)) = items.split_first() else { return false };
    let Some(name) = store.as_sym(head) else { return false };
    if env.contains(&name) {
        return false;
    }
    match store.name(name) {
        "quote" => matches!(args, [x] if store.items(*x).is_none_or(<[T]>::is_empty)),
        "if" => matches!(args, [c, t, e] if [c, t, e].iter().all(|&&a| check(store, callable, defined, a, env))),
        "let" => check_let(store, callable, defined, args, env),
        // A shift leaves the call to the closure path (`emit` deoptimizes); a reset is its body.
        "shift" => matches!(args, [_, _]),
        "reset" => matches!(args, [body] if check(store, callable, defined, *body, env)),
        _ if callable.contains_key(&name) => {
            callable.get(&name) == Some(&args.len()) && args.iter().all(|&a| check(store, callable, defined, a, env))
        }
        // A call of a definition that does not print natively deoptimizes (`emit`).
        _ if defined.contains(&name) => true,
        _ => writes_nothing(store, name) && args.iter().all(|&a| check(store, callable, defined, a, env)),
    }
}

/// Whether `name` is a kernel row that runs on words and does not write, assert or emit.
fn writes_nothing(store: &Store, name: Sym) -> bool {
    kernel::lookup(store, name).and_then(|p| p.word.map(|_| p.effect)).is_some_and(|e| matches!(e, Effect::Pure | Effect::Alloc | Effect::Read))
}

fn check_let(store: &Store, callable: &Callable, defined: &[Sym], args: &[T], env: &mut Vec<Sym>) -> bool {
    let [bindings, body] = args else { return false };
    let depth = env.len();
    let ok = bind_all(store, callable, defined, *bindings, env) && check(store, callable, defined, *body, env);
    env.truncate(depth);
    ok
}

/// Checks each `(name init)` in order, pushing the names: a later init sees the earlier ones.
fn bind_all(store: &Store, callable: &Callable, defined: &[Sym], bindings: T, env: &mut Vec<Sym>) -> bool {
    let Some(pairs) = store.items(bindings) else { return false };
    for &pair in pairs {
        let Some(&[name, init]) = store.items(pair) else { return false };
        let Some(s) = store.as_sym(name) else { return false };
        if !check(store, callable, defined, init, env) {
            return false;
        }
        env.push(s);
    }
    true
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
    let by_name: FxHashMap<Sym, usize> = live.iter().filter_map(|&i| cands[i].name.map(|n| (n, i))).collect();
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

/// Whether compiling a candidate pays: a lifted closure (a loop body, the hot code of a Lua loop)
/// or a definition that calls itself in tail position (a loop). Compiling costs about a
/// millisecond per body, so the straight-line definitions stay closures.
pub fn worth_compiling(store: &Store, c: &Candidate) -> bool {
    c.name.is_none() || calls_itself(store, c.name, c.body)
}

/// Whether `t` contains a call of `name` in its head position.
fn calls_itself(store: &Store, name: Option<Sym>, t: T) -> bool {
    let Node::List(items) = store.node(t) else { return false };
    let head = items.first().and_then(|&h| store.as_sym(h));
    (head.is_some() && head == name) || items.iter().any(|&i| calls_itself(store, name, i))
}
