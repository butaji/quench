//! Uniqueness types (Clean; Barendsen and Smetsers), so pure table updates cost what mutation
//! costs. QuenchCode updates a table by value: `(assoc t k v)` is `t` with `k` set to `v`,
//! `(conj l v)` is `l` with `v` appended, both new values. Where the compiler proves `t` unique (no
//! one else can observe it), the update happens in place: `(do (put! t k v) t)`. Elsewhere it is
//! the `assoc`/`conj` primitive, which copies (Perceus's reuse, decided statically).
//!
//! A value is unique when it is fresh (`table`, `list`, `list*`, an update's result, `copy`, a
//! call of a function whose result type is unique) or a variable bound to a unique value and used
//! linearly: at most one consuming use on every path, no read after it, never captured by a `fn`
//! or used in a loop. `get`, `len`, `kind`, `next` and comparisons only read. A function's
//! uniqueness type is its consumed parameters (linear, and updated or passed on to a consumed
//! parameter) and whether its result is unique. A function with consumed parameters compiles twice:
//! `f%u`, whose consumed parameters are unique and updated in place, which the program's calls use
//! when their arguments are unique; and `f`, which copies them, for every other caller.

use std::collections::{HashMap, HashSet};

use super::head;
use crate::tree::Tree;

const ASSOC: &str = "assoc";
const CONJ: &str = "conj";
const COPY: &str = "copy";
/// The suffix of a function's entry whose consumed parameters are unique.
const UNIQUE_ENTRY: &str = "%u";
/// The forms whose value is a table no one else holds.
const FRESH: &[&str] = &["table", "list", "list*", ASSOC, CONJ, COPY];
/// The operations that read a table without keeping it.
const BORROW: &[&str] = &["get", "len", "kind", "next", "=", "<", "<=", ">", ">=", "not"];
const LOOPS: &[&str] = &["while", "for", "forin"];

/// How a variable is used along the worst path: its consuming uses, and whether it is used
/// non-linearly (a second consumption, a read after one, a capture, a use in a loop).
#[derive(Clone, Copy, Default)]
struct Use {
    consumed: bool,
    shared: bool,
}

impl Use {
    fn consume(self) -> Use {
        Use { consumed: true, shared: self.shared || self.consumed }
    }
    fn read(self) -> Use {
        Use { shared: self.shared || self.consumed, ..self }
    }
    fn join(self, o: Use) -> Use {
        Use { consumed: self.consumed || o.consumed, shared: self.shared || o.shared }
    }
    fn shared() -> Use {
        Use { consumed: true, shared: true }
    }
}

fn is(e: &Tree, x: &str) -> bool {
    matches!(e, Tree::Sym(s) if s == x)
}

fn occurs(e: &Tree, x: &str) -> bool {
    match e {
        Tree::Sym(s) => s == x,
        Tree::List(items) => !matches!(head(e), Some(("quote", _))) && items.iter().any(|i| occurs(i, x)),
        _ => false,
    }
}

fn seq(forms: &[Tree], x: &str, u: Use) -> Use {
    forms.iter().fold(u, |u, e| uses(e, x, u))
}

/// `x`'s use state after evaluating `e` from state `u`, on the worst path.
fn uses(e: &Tree, x: &str, u: Use) -> Use {
    let Tree::List(items) = e else { return if is(e, x) { u.consume() } else { u } };
    match head(e) {
        Some(("quote", _)) => u,
        Some(("if", [c, arms @ ..])) => {
            let u = uses(c, x, u);
            arms.iter().map(|a| uses(a, x, u)).chain((arms.len() < 2).then_some(u)).fold(u, Use::join)
        }
        Some(("cond", clauses)) => cond_uses(clauses, x, u),
        Some(("let", [Tree::List(bs), body @ ..])) => let_uses(bs, body, x, u),
        Some((h, rest)) if h == "fn" || LOOPS.contains(&h) => {
            if rest.iter().any(|r| occurs(r, x)) { Use::shared() } else { u }
        }
        Some((h, args)) if BORROW.contains(&h) => args.iter().fold(u, |u, a| if is(a, x) { u.read() } else { uses(a, x, u) }),
        // A call: its arguments are evaluated first, then the callee consumes the ones it is given.
        _ => {
            let after = items.iter().fold(u, |u, a| if is(a, x) { u } else { uses(a, x, u) });
            items.iter().filter(|a| is(a, x)).fold(after, |u, _| u.consume())
        }
    }
}

fn cond_uses(clauses: &[Tree], x: &str, u: Use) -> Use {
    let (mut tested, mut out, mut exhaustive) = (u, u, false);
    for c in clauses {
        let Tree::List(cl) = c else { continue };
        let Some((test, body)) = cl.split_first() else { continue };
        exhaustive = is(test, "else");
        if !exhaustive {
            tested = uses(test, x, tested);
        }
        out = out.join(seq(body, x, tested));
    }
    if exhaustive { out } else { out.join(tested) }
}

fn let_uses(bs: &[Tree], body: &[Tree], x: &str, mut u: Use) -> Use {
    for b in bs {
        let Tree::List(p) = b else { continue };
        u = p.get(1).map_or(u, |init| uses(init, x, u));
        if p.first().is_some_and(|n| is(n, x)) {
            return u;
        }
    }
    seq(body, x, u)
}

fn linear(forms: &[Tree], x: &str) -> bool {
    !seq(forms, x, Use::default()).shared
}

/// A program function's uniqueness type.
#[derive(Clone)]
struct Sig {
    consumed: Vec<bool>,
    unique_result: bool,
}

struct Function<'a> {
    params: Vec<&'a str>,
    body: &'a [Tree],
}

/// A `(define (f params...) body...)` whose parameters are all names.
fn function(f: &Tree) -> Option<(&str, Function<'_>)> {
    let ("define", [Tree::List(sig), body @ ..]) = head(f)? else { return None };
    let (Tree::Sym(name), params) = sig.split_first()? else { return None };
    let params = params.iter().map(|p| if let Tree::Sym(s) = p { (s != "...").then_some(s.as_str()) } else { None }).collect::<Option<Vec<_>>>()?;
    Some((name, Function { params, body }))
}

struct Program<'a> {
    fns: HashMap<&'a str, Function<'a>>,
    sigs: HashMap<&'a str, Sig>,
}

impl<'a> Program<'a> {
    fn new(forms: &'a [Tree]) -> Program<'a> {
        let fns: HashMap<_, _> = forms.iter().filter_map(function).collect();
        let sigs = fns.iter().map(|(n, f)| (*n, Sig { consumed: vec![false; f.params.len()], unique_result: true })).collect();
        let mut p = Program { fns, sigs };
        p.infer_consumed();
        p.infer_results();
        p
    }

    fn sig(&self, callee: &str) -> Option<&Sig> {
        self.sigs.get(callee.strip_suffix(UNIQUE_ENTRY).unwrap_or(callee))
    }

    /// Consumed parameters: the least fixpoint (a parameter passed on to a consumed one is consumed).
    fn infer_consumed(&mut self) {
        loop {
            let found: Vec<(&str, usize)> = self.fns.iter().flat_map(|(n, f)| f.params.iter().enumerate().filter(|(i, p)| !self.sigs[n].consumed[*i] && linear(f.body, p) && f.body.iter().any(|b| self.updates(b, p))).map(move |(i, _)| (*n, i))).collect();
            if found.is_empty() {
                return;
            }
            for (n, i) in found {
                self.sigs.get_mut(n).expect("a program function").consumed[i] = true;
            }
        }
    }

    /// Whether `e` updates `x` or passes it to a consumed parameter.
    fn updates(&self, e: &Tree, x: &str) -> bool {
        let Tree::List(items) = e else { return false };
        match head(e) {
            Some(("quote", _)) => false,
            Some((ASSOC | CONJ, [t, ..])) if is(t, x) => true,
            Some((g, args)) if self.sig(g).is_some_and(|s| args.iter().zip(&s.consumed).any(|(a, c)| *c && is(a, x))) => true,
            _ => items.iter().any(|i| self.updates(i, x)),
        }
    }

    /// Unique results: the greatest fixpoint (a recursive call's result is unique if its base is).
    fn infer_results(&mut self) {
        loop {
            let lost: Vec<&str> = self.fns.iter().filter(|(n, f)| self.sigs[*n].unique_result && !self.unique_body(n, f)).map(|(n, _)| *n).collect();
            if lost.is_empty() {
                return;
            }
            for n in lost {
                self.sigs.get_mut(n).expect("a program function").unique_result = false;
            }
        }
    }

    fn unique_body(&self, name: &str, f: &Function) -> bool {
        let env = self.entry_env(name, f);
        f.body.last().is_some_and(|last| self.unique(last, &env))
    }

    /// The unique variables at a function's entry: its consumed parameters.
    fn entry_env(&self, name: &str, f: &Function) -> HashSet<String> {
        let consumed = &self.sigs[name].consumed;
        f.params.iter().zip(consumed).filter(|(_, c)| **c).map(|(p, _)| p.to_string()).collect()
    }

    fn unique(&self, e: &Tree, env: &HashSet<String>) -> bool {
        match e {
            Tree::Sym(s) => env.contains(s),
            _ => match head(e) {
                Some((h, _)) if FRESH.contains(&h) => true,
                Some(("if", [_, a, b])) => self.unique(a, env) && self.unique(b, env),
                Some(("do", [.., last])) => self.unique(last, env),
                Some(("let", [Tree::List(bs), body @ .., last])) => self.unique(last, &self.let_env(bs, body, last, env)),
                Some((g, _)) => self.sig(g).is_some_and(|s| s.unique_result),
                None => false,
            },
        }
    }

    /// The unique variables in a `let`'s body: `env` without the names it binds, with those bound
    /// to a unique value and used linearly in the rest of the `let`.
    fn let_env(&self, bs: &[Tree], body: &[Tree], last: &Tree, env: &HashSet<String>) -> HashSet<String> {
        let mut inner = env.clone();
        let rest: Vec<Tree> = body.iter().chain(std::iter::once(last)).cloned().collect();
        for (i, b) in bs.iter().enumerate() {
            let Tree::List(p) = b else { continue };
            let (Some(Tree::Sym(n)), Some(init)) = (p.first(), p.get(1)) else { continue };
            let scope: Vec<Tree> = bs[i + 1..].iter().filter_map(|b| if let Tree::List(p) = b { p.get(1).cloned() } else { None }).chain(rest.iter().cloned()).collect();
            let unique = self.unique(init, &inner) && linear(&scope, n);
            inner.remove(n);
            if unique {
                inner.insert(n.clone());
            }
        }
        inner
    }
}

/// The program with its table updates lowered: in place where the value is unique.
pub fn lower(forms: Vec<Tree>) -> Vec<Tree> {
    let program = Program::new(&forms);
    let mut rw = Rewrite { p: &program, fresh: 0 };
    let out = forms.iter().flat_map(|f| rw.top(f)).collect();
    out
}

struct Rewrite<'p, 'a> {
    p: &'p Program<'a>,
    fresh: usize,
}

impl Rewrite<'_, '_> {
    fn top(&mut self, f: &Tree) -> Vec<Tree> {
        let Some((name, func)) = function(f) else { return vec![self.expr(f, &HashSet::new())] };
        let sig = &self.p.sigs[name];
        let body = |rw: &mut Self, env| func.body.iter().map(|b| rw.expr(b, &env)).collect::<Vec<_>>();
        if !sig.consumed.contains(&true) {
            return vec![define(name, &func.params, body(self, HashSet::new()))];
        }
        let entry = format!("{name}{UNIQUE_ENTRY}");
        let copies = func.params.iter().zip(&sig.consumed).map(|(p, c)| if *c { form(COPY, [sym(p)]) } else { sym(p) });
        let env = self.p.entry_env(name, &func);
        vec![define(&entry, &func.params, body(self, env)), define(name, &func.params, vec![form(&entry, copies)])]
    }

    fn expr(&mut self, e: &Tree, env: &HashSet<String>) -> Tree {
        let Tree::List(items) = e else { return e.clone() };
        match head(e) {
            Some(("quote", _)) => e.clone(),
            Some(("let", [Tree::List(bs), body @ .., last])) => {
                let inner = self.p.let_env(bs, body, last, env);
                let bs = bs.iter().map(|b| self.expr(b, env)).collect();
                let body = body.iter().chain(std::iter::once(last)).map(|b| self.expr(b, &inner));
                form("let", std::iter::once(Tree::List(bs)).chain(body))
            }
            Some(("fn", [ps, body @ ..])) => {
                let inner: HashSet<String> = env.iter().filter(|v| !occurs(ps, v)).cloned().collect();
                form("fn", std::iter::once(ps.clone()).chain(body.iter().map(|b| self.expr(b, &inner))))
            }
            Some((op @ (ASSOC | CONJ), [t, rest @ ..])) if rest.len() == if op == ASSOC { 2 } else { 1 } => self.update(op, t, rest, env),
            Some((g, args)) => self.call(g, args, env),
            None => Tree::List(items.iter().map(|i| self.expr(i, env)).collect()),
        }
    }

    /// An update of `t`: in place if `t` is unique, else the copying primitive itself.
    fn update(&mut self, op: &str, t: &Tree, rest: &[Tree], env: &HashSet<String>) -> Tree {
        let target = self.expr(t, env);
        let rest: Vec<Tree> = rest.iter().map(|x| self.expr(x, env)).collect();
        if !self.p.unique(t, env) {
            return form(op, std::iter::once(target).chain(rest));
        }
        let place = |u: &Tree| {
            let key = if op == CONJ { vec![form("+", [form("len", [u.clone()]), Tree::Int(1)])] } else { Vec::new() };
            form("put!", std::iter::once(u.clone()).chain(key).chain(rest.iter().cloned()))
        };
        if let Tree::Sym(_) = t {
            return form("do", [place(&target), target]);
        }
        self.fresh += 1;
        let u = sym(&format!("u%{}", self.fresh));
        form("let", [Tree::List(vec![Tree::List(vec![u.clone(), target])]), place(&u), u])
    }

    fn call(&mut self, g: &str, args: &[Tree], env: &HashSet<String>) -> Tree {
        let entry = match self.p.sig(g) {
            Some(s) if s.consumed.contains(&true) && args.iter().zip(&s.consumed).all(|(a, c)| !c || self.p.unique(a, env)) => format!("{g}{UNIQUE_ENTRY}"),
            _ => g.to_string(),
        };
        form(&entry, args.iter().map(|a| self.expr(a, env)))
    }
}

/// `(head args...)`.
fn form(head: &str, args: impl IntoIterator<Item = Tree>) -> Tree {
    Tree::List(std::iter::once(sym(head)).chain(args).collect())
}

fn sym(s: &str) -> Tree {
    Tree::Sym(s.into())
}

fn define(name: &str, params: &[&str], body: Vec<Tree>) -> Tree {
    let sig = std::iter::once(name).chain(params.iter().copied()).map(sym).collect();
    form("define", std::iter::once(Tree::List(sig)).chain(body))
}
