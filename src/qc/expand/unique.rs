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
//! when their arguments are unique; and `f`, which copies them, for every other caller. A function
//! is any name bound once to a `fn` (`functions.rs`): a `define`, the generated compilers' `set!`
//! or a `letrec*` binding, under the one rule.

use crate::hash::{FastMap, FastSet};

use super::functions::{Binder, Function, bindings, defined, functions};
use crate::block::{Blocks, Head, Kind, Ref};

/// The suffix of a function's entry whose consumed parameters are unique.
const UNIQUE_ENTRY: &str = "%u";
/// The forms whose value is a table no one else holds.
const FRESH: &[Head] = &[Head::Table, Head::List, Head::ListStar, Head::Assoc, Head::Conj, Head::Copy];
/// The operations that read a table without keeping it.
const BORROW: &[Head] = &[Head::Get, Head::Len, Head::Kind, Head::Next, Head::Same, Head::Lt, Head::Le, Head::Gt, Head::Ge, Head::Not];
const LOOPS: &[Head] = &[Head::While, Head::For, Head::ForIn];

/// How a variable is used along the worst path: whether it was consumed, and whether it is used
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
    const SHARED: Use = Use { consumed: true, shared: true };
}

fn occurs(b: &Blocks, e: Ref, x: Ref) -> bool {
    match b.list(e) {
        _ if e == x => true,
        Some(items) => b.quoted(e).is_none() && items.iter().any(|&i| occurs(b, i, x)),
        None => false,
    }
}

fn seq(b: &Blocks, forms: &[Ref], x: Ref, u: Use) -> Use {
    forms.iter().fold(u, |u, &e| uses(b, e, x, u))
}

/// `x`'s use state after evaluating `e` from state `u`, on the worst path.
fn uses(b: &Blocks, e: Ref, x: Ref, u: Use) -> Use {
    if e == x {
        return u.consume();
    }
    let Some(items) = b.list(e) else { return u };
    match b.head_form(e) {
        Some((Head::Quote, _)) => u,
        Some((Head::If, [c, arms @ ..])) => {
            let u = uses(b, *c, x, u);
            arms.iter().map(|&a| uses(b, a, x, u)).chain((arms.len() < 2).then_some(u)).fold(u, Use::join)
        }
        Some((Head::Cond, clauses)) => cond_uses(b, clauses, x, u),
        Some((Head::Let, [bs, body @ ..])) => let_uses(b, &bindings(b, *bs), body, x, u),
        Some((Head::Letrec, [bs, body @ ..])) => letrec_uses(b, &bindings(b, *bs), body, x, u),
        Some((h, rest)) if h == Head::Fn || LOOPS.contains(&h) => {
            if rest.iter().any(|&r| occurs(b, r, x)) { Use::SHARED } else { u }
        }
        Some((h, args)) if BORROW.contains(&h) => args.iter().fold(u, |u, &a| if a == x { u.read() } else { uses(b, a, x, u) }),
        // A call: its arguments are evaluated first, then the callee consumes the ones it is given.
        _ => {
            let after = items.iter().fold(u, |u, &a| if a == x { u } else { uses(b, a, x, u) });
            items.iter().filter(|&&a| a == x).fold(after, |u, _| u.consume())
        }
    }
}

fn cond_uses(b: &Blocks, clauses: &[Ref], x: Ref, u: Use) -> Use {
    let (mut tested, mut out, mut exhaustive) = (u, u, false);
    for &c in clauses {
        let Some((&test, body)) = b.list(c).and_then(|cl| cl.split_first()) else { continue };
        exhaustive = test == Ref::head(Head::Else);
        if !exhaustive {
            tested = uses(b, test, x, tested);
        }
        out = out.join(seq(b, body, x, tested));
    }
    if exhaustive { out } else { out.join(tested) }
}

fn let_uses(b: &Blocks, bs: &[(Ref, Ref)], body: &[Ref], x: Ref, mut u: Use) -> Use {
    for &(name, init) in bs {
        u = uses(b, init, x, u);
        if name == x {
            return u;
        }
    }
    seq(b, body, x, u)
}

/// `letrec*` binds its names over all its inits and body: a binding of `x` shadows it there.
fn letrec_uses(b: &Blocks, bs: &[(Ref, Ref)], body: &[Ref], x: Ref, u: Use) -> Use {
    if bs.iter().any(|&(name, _)| name == x) {
        return u;
    }
    let u = bs.iter().fold(u, |u, &(_, init)| uses(b, init, x, u));
    seq(b, body, x, u)
}

fn linear(b: &Blocks, forms: &[Ref], x: Ref) -> bool {
    !seq(b, forms, x, Use::default()).shared
}

/// A program function's uniqueness type.
#[derive(Clone)]
struct Sig {
    consumed: Vec<bool>,
    unique_result: bool,
}

/// A program function's parameter: the function and the parameter's position.
type Param = (Ref, usize);

struct Program {
    fns: FastMap<Ref, Function>,
    sigs: FastMap<Ref, Sig>,
    /// Each function's unique entry, `f%u`, by the function's name and by its own.
    entries: FastMap<Ref, Ref>,
    /// The function a callee names, by its name or by its unique entry.
    owners: FastMap<Ref, Ref>,
}

impl Program {
    fn new(b: &mut Blocks, forms: &[Ref]) -> Program {
        let fns = functions(b, forms);
        let sigs = fns.iter().map(|(n, f)| (*n, Sig { consumed: vec![false; f.params.len()], unique_result: true })).collect();
        let entries: FastMap<Ref, Ref> = fns.keys().map(|&n| (n, b.symbol(format!("{}{UNIQUE_ENTRY}", b.sym(n).unwrap_or_default()).as_bytes()))).collect();
        let owners: FastMap<Ref, Ref> = entries.iter().flat_map(|(&n, &e)| [(n, n), (e, n)]).collect();
        let mut p = Program { fns, sigs, entries, owners };
        p.infer_consumed(b);
        p.infer_results(b);
        p
    }

    fn sig(&self, callee: Ref) -> Option<&Sig> {
        self.sigs.get(self.owners.get(&callee)?)
    }

    /// Consumed parameters: the least fixpoint (a parameter passed on to a consumed one is
    /// consumed), by propagation. Each linear parameter's body is read once, for whether an update
    /// takes it and which parameters it is passed to; consumption then flows back along those.
    fn infer_consumed(&mut self, b: &Blocks) {
        let mut passed_to: FastMap<Param, Vec<Param>> = FastMap::default();
        let mut work = Vec::new();
        for (&n, f) in &self.fns {
            for (i, &p) in f.params.iter().enumerate().filter(|&(_, &p)| linear(b, &f.body, p)) {
                let (mut updated, mut to) = (false, Vec::new());
                f.body.iter().for_each(|&e| self.flows(b, e, p, &mut updated, &mut to));
                if updated {
                    work.push((n, i));
                }
                to.into_iter().for_each(|t| passed_to.entry(t).or_default().push((n, i)));
            }
        }
        while let Some((n, i)) = work.pop() {
            let consumed = &mut self.sigs.get_mut(&n).expect("a program function").consumed[i];
            if !*consumed {
                *consumed = true;
                work.extend(passed_to.get(&(n, i)).into_iter().flatten());
            }
        }
    }

    /// Where `x` goes in `e`: whether an update takes it, and the program parameters it is passed to.
    fn flows(&self, b: &Blocks, e: Ref, x: Ref, updated: &mut bool, to: &mut Vec<Param>) {
        let Some(items) = b.list(e) else { return };
        match b.head_form(e) {
            Some((Head::Quote, _)) => {}
            Some((Head::Assoc | Head::Conj, [t, ..])) if *t == x => *updated = true,
            _ => {
                if let Some(&owner) = items.first().and_then(|h| self.owners.get(h)) {
                    to.extend(items[1..].iter().enumerate().filter(|&(_, a)| *a == x).map(|(j, _)| (owner, j)));
                }
                items.iter().for_each(|&i| self.flows(b, i, x, updated, to));
            }
        }
    }

    /// Unique results: the greatest fixpoint (a recursive call's result is unique if its base is).
    fn infer_results(&mut self, b: &Blocks) {
        loop {
            let lost: Vec<Ref> = self.fns.iter().filter(|(n, f)| self.sigs[*n].unique_result && !self.unique_body(b, **n, f)).map(|(n, _)| *n).collect();
            if lost.is_empty() {
                return;
            }
            for n in lost {
                self.sigs.get_mut(&n).expect("a program function").unique_result = false;
            }
        }
    }

    fn unique_body(&self, b: &Blocks, name: Ref, f: &Function) -> bool {
        let env = self.entry_env(name, f);
        f.body.last().is_some_and(|&last| self.unique(b, last, &env))
    }

    /// The unique variables at a function's entry: its consumed parameters.
    fn entry_env(&self, name: Ref, f: &Function) -> FastSet<Ref> {
        f.params.iter().zip(&self.sigs[&name].consumed).filter(|(_, c)| **c).map(|(p, _)| *p).collect()
    }

    fn unique(&self, b: &Blocks, e: Ref, env: &FastSet<Ref>) -> bool {
        if e.kind() == Kind::Sym {
            return env.contains(&e);
        }
        match b.head_form(e) {
            Some((h, _)) if FRESH.contains(&h) => true,
            Some((Head::If, [_, a, c])) => self.unique(b, *a, env) && self.unique(b, *c, env),
            Some((Head::Do, [.., last])) => self.unique(b, *last, env),
            Some((Head::Let, [bs, body @ ..])) if !body.is_empty() => self.unique(b, body[body.len() - 1], &self.let_env(b, *bs, body, env)),
            Some((Head::Cond, clauses)) => clauses.iter().all(|&c| matches!(b.list(c), Some([_, .., last]) if self.unique(b, *last, env))),
            Some((Head::LetValues, [binding, .., last])) => self.unique(b, *last, &self.without(b, *binding, env)),
            _ => b.list(e).and_then(|i| self.sig(*i.first()?)).is_some_and(|s| s.unique_result),
        }
    }

    /// `env` without the names a `let-values` binding `((names...) init)` binds: none is unique.
    fn without(&self, b: &Blocks, binding: Ref, env: &FastSet<Ref>) -> FastSet<Ref> {
        let names = b.list(binding).and_then(|bd| bd.first().copied()).and_then(|n| b.list(n)).unwrap_or_default();
        env.iter().copied().filter(|v| !names.contains(v)).collect()
    }

    /// The unique variables in a `let`'s body: `env` without the names it binds, with those bound
    /// to a unique value and used linearly in the rest of the `let`.
    fn let_env(&self, b: &Blocks, bs: Ref, body: &[Ref], env: &FastSet<Ref>) -> FastSet<Ref> {
        let mut inner = env.clone();
        let pairs = bindings(b, bs);
        for (i, &(name, init)) in pairs.iter().enumerate() {
            let scope: Vec<Ref> = pairs[i + 1..].iter().map(|&(_, l)| l).chain(body.iter().copied()).collect();
            let unique = self.unique(b, init, &inner) && linear(b, &scope, name);
            inner.remove(&name);
            if unique {
                inner.insert(name);
            }
        }
        inner
    }
}

/// The program with its table updates lowered: in place where the value is unique.
pub fn lower(b: &mut Blocks, forms: &[Ref]) -> Vec<Ref> {
    // Only an update makes a value consumed: a program with none is its own lowering.
    if !forms.iter().any(|&f| updates(b, f)) {
        return forms.to_vec();
    }
    let p = Program::new(b, forms);
    let mut rw = Rewrite { p: &p, b, fresh: 0 };
    forms.iter().flat_map(|&f| rw.top(f)).collect()
}

/// Whether `e` holds an `assoc` or `conj` form anywhere.
fn updates(b: &Blocks, e: Ref) -> bool {
    let Some(items) = b.list(e) else { return false };
    matches!(items.first().and_then(|&h| Head::of(h)), Some(Head::Assoc | Head::Conj)) || items.iter().any(|&i| updates(b, i))
}

struct Rewrite<'p, 'b> {
    p: &'p Program,
    b: &'b mut Blocks,
    fresh: usize,
}

impl Rewrite<'_, '_> {
    fn sym(&mut self, s: &str) -> Ref {
        self.b.symbol(s.as_bytes())
    }

    fn node(&mut self, items: impl IntoIterator<Item = Ref>) -> Ref {
        let items: Vec<Ref> = items.into_iter().collect();
        self.b.node_of(&items)
    }

    /// A top-level form: a function's definitions side by side, anything else rewritten.
    fn top(&mut self, f: Ref) -> Vec<Ref> {
        match self.program_function(f) {
            Some((name, func)) => self.definitions(name, &func),
            None => vec![self.expr(f, &FastSet::default())],
        }
    }

    /// The program function a `define` or `set!` binds.
    fn program_function(&self, f: Ref) -> Option<(Ref, Function)> {
        defined(self.b, f).filter(|(n, _)| self.p.fns.contains_key(n))
    }

    /// A function's bodies by the name each is bound to: its unique entry and its copying one
    /// when it consumes parameters, else itself.
    fn split(&mut self, name: Ref, func: &Function) -> Vec<(Ref, Vec<Ref>)> {
        let consumed = self.p.sigs[&name].consumed.clone();
        if !consumed.contains(&true) {
            return vec![(name, func.body.iter().map(|&e| self.expr(e, &FastSet::default())).collect())];
        }
        let entry = self.p.entries[&name];
        let env = self.p.entry_env(name, func);
        let unique = func.body.iter().map(|&e| self.expr(e, &env)).collect();
        let copy = Ref::head(Head::Copy);
        let args: Vec<Ref> = func.params.iter().zip(&consumed).map(|(&p, &c)| if c { self.node([copy, p]) } else { p }).collect();
        let call = self.node(std::iter::once(entry).chain(args));
        vec![(entry, unique), (name, vec![call])]
    }

    /// A function's definitions, each bound as the function itself is.
    fn definitions(&mut self, name: Ref, func: &Function) -> Vec<Ref> {
        let split = self.split(name, func);
        split.into_iter().map(|(n, body)| self.bind(func.binder, n, &func.params, body)).collect()
    }

    /// `name` bound to the function of `params` and `body` by `binder`.
    fn bind(&mut self, binder: Binder, name: Ref, params: &[Ref], body: Vec<Ref>) -> Ref {
        let ps = self.node(params.iter().copied());
        if let Binder::Define = binder {
            let sig = self.node(std::iter::once(name).chain(params.iter().copied()));
            return self.node([Ref::head(Head::Define), sig].into_iter().chain(body));
        }
        let lambda = self.node([Ref::head(Head::Fn), ps].into_iter().chain(body));
        match binder {
            Binder::Set => self.node([Ref::head(Head::Set), name, lambda]),
            _ => self.node([name, lambda]),
        }
    }

    fn expr(&mut self, e: Ref, env: &FastSet<Ref>) -> Ref {
        let Some(items) = self.b.list(e).map(<[Ref]>::to_vec) else { return e };
        // A form is a list headed by a symbol; a call of a program function is one too, its head
        // not a predeclared head.
        let Some(&first) = items.first().filter(|&&h| self.b.sym(h).is_some()) else {
            let out: Vec<Ref> = items.iter().map(|&i| self.expr(i, env)).collect();
            return self.node(out);
        };
        let args = &items[1..];
        match (Head::of(first), args) {
            (Some(Head::Quote), _) => e,
            (Some(Head::Define | Head::Set), _) if let Some((name, func)) = self.program_function(e) => {
                let defs = self.definitions(name, &func);
                if let [one] = defs[..] { one } else { self.node(std::iter::once(Ref::head(Head::Do)).chain(defs)) }
            }
            (Some(Head::Let), [bs, body @ ..]) if !body.is_empty() => self.let_(*bs, body, env),
            (Some(Head::Letrec), [bs, body @ ..]) => self.letrec(*bs, body, env),
            (Some(Head::Fn), [ps, body @ ..]) => {
                let inner: FastSet<Ref> = env.iter().copied().filter(|&v| !occurs(self.b, *ps, v)).collect();
                let body: Vec<Ref> = body.iter().map(|&x| self.expr(x, &inner)).collect();
                self.node([Ref::head(Head::Fn), *ps].into_iter().chain(body))
            }
            (Some(Head::Assoc), [t, k, v]) => self.update(Head::Assoc, *t, &[*k, *v], env),
            (Some(Head::Conj), [t, v]) => self.update(Head::Conj, *t, &[*v], env),
            _ => self.call(e, args, env),
        }
    }

    fn let_(&mut self, bs: Ref, body: &[Ref], env: &FastSet<Ref>) -> Ref {
        let inner = self.p.let_env(self.b, bs, body, env);
        let bindings = self.b.list(bs).unwrap_or_default().to_vec();
        let bindings: Vec<Ref> = bindings.iter().map(|&x| self.expr(x, env)).collect();
        let bs = self.node(bindings);
        let body: Vec<Ref> = body.iter().map(|&x| self.expr(x, &inner)).collect();
        self.node([Ref::head(Head::Let), bs].into_iter().chain(body))
    }

    /// `letrec*`: its names are no unique values in its inits or body; a function it binds has
    /// its own bindings (`definitions`).
    fn letrec(&mut self, bs: Ref, body: &[Ref], env: &FastSet<Ref>) -> Ref {
        let bindings = self.b.list(bs).unwrap_or_default().to_vec();
        let names: Vec<Ref> = bindings.iter().filter_map(|&binding| self.b.list(binding)?.first().copied()).collect();
        let inner: FastSet<Ref> = env.iter().copied().filter(|v| !names.contains(v)).collect();
        let mut out = Vec::with_capacity(bindings.len());
        let p = self.p;
        for &binding in &bindings {
            match self.b.list(binding).and_then(|x| p.fns.get(x.first()?)) {
                Some(func) => {
                    let name = self.b.list(binding).map_or(binding, |x| x[0]);
                    out.extend(self.definitions(name, func));
                }
                None => out.push(self.expr(binding, &inner)),
            }
        }
        let bs = self.node(out);
        let body: Vec<Ref> = body.iter().map(|&x| self.expr(x, &inner)).collect();
        self.node([Ref::head(Head::Letrec), bs].into_iter().chain(body))
    }

    /// An update of `t`: in place if `t` is unique, else the copying primitive itself.
    fn update(&mut self, op: Head, t: Ref, rest: &[Ref], env: &FastSet<Ref>) -> Ref {
        let target = self.expr(t, env);
        let rest: Vec<Ref> = rest.iter().map(|&x| self.expr(x, env)).collect();
        if !self.p.unique(self.b, t, env) {
            return self.node([Ref::head(op), target].into_iter().chain(rest));
        }
        if t.kind() == Kind::Sym {
            let put = self.place(op, target, &rest);
            return self.node([Ref::head(Head::Do), put, target]);
        }
        self.fresh += 1;
        let u = self.sym(&format!("u%{}", self.fresh));
        let binding = self.node([u, target]);
        let bs = self.node([binding]);
        let put = self.place(op, u, &rest);
        self.node([Ref::head(Head::Let), bs, put, u])
    }

    /// `(put! u k v)` for `(assoc u k v)`, `(put! u (+ (len u) 1) v)` for `(conj u v)`.
    fn place(&mut self, op: Head, u: Ref, rest: &[Ref]) -> Ref {
        let key = if op == Head::Conj {
            let len = self.node([Ref::head(Head::Len), u]);
            let one = self.b.int(1);
            vec![self.node([Ref::head(Head::Add), len, one])]
        } else {
            Vec::new()
        };
        self.node([Ref::head(Head::Put), u].into_iter().chain(key).chain(rest.iter().copied()))
    }

    /// A call (or any other form) with its parts rewritten; a call of a function consuming
    /// parameters goes to its unique entry when the arguments it consumes are unique.
    fn call(&mut self, e: Ref, args: &[Ref], env: &FastSet<Ref>) -> Ref {
        let head = self.b.list(e).map_or(e, |i| i[0]);
        let entry = match self.p.sigs.get(&head) {
            Some(s) if s.consumed.contains(&true) && args.iter().zip(&s.consumed).all(|(&a, c)| !c || self.p.unique(self.b, a, env)) => self.p.entries[&head],
            _ => head,
        };
        let args: Vec<Ref> = args.iter().map(|&a| self.expr(a, env)).collect();
        self.node(std::iter::once(entry).chain(args))
    }
}
