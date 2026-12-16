//! Rule: pattern + fact guard + replacement, all terms.
//!
//! `(rule name pattern replacement (guard (?x kind bound) ...))`. Symbols starting with `?`
//! in the pattern bind subterms; the guard holds when every bound subterm's fact of `kind` is
//! known and sits under `bound`. A literal number is its own fact. Macros, PE steps,
//! optimizations, lowering and printers are all rules run by `Rules::rewrite`; a rule is a
//! term, so it can retire like any other dependent when a fact it rested on rises.

use rustc_hash::FxHashMap;

use crate::fact::{Facts, Key};
use crate::term::{Node, Store, Sym, T};

pub type Bindings = FxHashMap<Sym, T>;

pub struct Rule {
    /// The rule's own term: its identity for retirement.
    pub term: T,
    pattern: T,
    replacement: T,
    guard: Vec<(Sym, Sym, T)>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct BadRule(pub T);

impl Rule {
    /// Reads a rule term.
    pub fn parse(store: &Store, term: T) -> Result<Self, BadRule> {
        let bad = || BadRule(term);
        let Some(&[head, _name, pattern, replacement, ref rest @ ..]) = store.items(term) else {
            return Err(bad());
        };
        if !store.is(head, "rule") {
            return Err(bad());
        }
        let guard = match rest {
            [] => Vec::new(),
            &[g] => parse_guard(store, g).ok_or_else(bad)?,
            _ => return Err(bad()),
        };
        Ok(Self { term, pattern, replacement, guard })
    }

    /// The bindings under which this rule rewrites `t`.
    pub fn matches(&self, store: &mut Store, facts: &Facts, t: T) -> Option<Bindings> {
        self.matches_reading(store, facts, t, &mut Vec::new())
    }

    /// `matches`, recording in `reads` the facts the guard relied on: whoever keeps the
    /// rewrite subscribes to them, so it retires when one of them rises.
    pub fn matches_reading(&self, store: &mut Store, facts: &Facts, t: T, reads: &mut Vec<Key>) -> Option<Bindings> {
        let mut binds = Bindings::default();
        if !pattern_match(store, self.pattern, t, &mut binds) {
            return None;
        }
        let holds = self.guard.iter().all(|&(var, kind, bound)| {
            binds.get(&var).is_some_and(|&v| fact_under(store, facts, v, kind, bound))
        });
        if holds {
            let bound = self.guard.iter().filter_map(|&(var, kind, _)| Some((*binds.get(&var)?, kind)));
            reads.extend(bound.filter(|&(v, _)| !matches!(store.node(v), Node::Int(_) | Node::F64(_))));
        }
        holds.then_some(binds)
    }
}

fn parse_guard(store: &Store, g: T) -> Option<Vec<(Sym, Sym, T)>> {
    let items = store.items(g)?;
    if !store.is(*items.first()?, "guard") {
        return None;
    }
    items[1..]
        .iter()
        .map(|&c| match store.items(c)? {
            &[var, kind, bound] => Some((store.as_sym(var)?, store.as_sym(kind)?, bound)),
            _ => None,
        })
        .collect()
}

fn fact_under(store: &mut Store, facts: &Facts, v: T, kind: Sym, bound: T) -> bool {
    let known = match store.node(v) {
        Node::Int(_) | Node::F64(_) => Some(v),
        _ => facts.get(v, kind),
    };
    known.is_some_and(|k| facts.leq(store, kind, k, bound))
}

/// A pattern variable: a symbol whose name starts with `?`.
#[must_use]
pub fn pattern_var(store: &Store, t: T) -> Option<Sym> {
    store.as_sym(t).filter(|&s| store.name(s).starts_with('?'))
}

/// Matches `pattern` against `t`, extending `binds`. A variable bound twice must bind equal
/// terms (hash-consing makes that O(1)).
pub fn pattern_match(store: &Store, pattern: T, t: T, binds: &mut Bindings) -> bool {
    if let Some(var) = pattern_var(store, pattern) {
        return *binds.entry(var).or_insert(t) == t;
    }
    match (store.items(pattern), store.items(t)) {
        (Some(ps), Some(ts)) if ps.len() == ts.len() => {
            let pairs: Vec<(T, T)> = ps.iter().copied().zip(ts.iter().copied()).collect();
            pairs.into_iter().all(|(p, x)| pattern_match(store, p, x, binds))
        }
        _ => pattern == t,
    }
}

/// `template` with every bound variable replaced.
pub fn substitute(store: &mut Store, template: T, binds: &Bindings) -> T {
    if let Some(var) = pattern_var(store, template) {
        return binds.get(&var).copied().unwrap_or(template);
    }
    let Some(items) = store.items(template).map(<[T]>::to_vec) else {
        return template;
    };
    let out: Vec<T> = items.into_iter().map(|i| substitute(store, i, binds)).collect();
    store.list(&out)
}

/// The rule set: one rewrite engine for every rule, whoever added it and at whatever stage.
#[derive(Default)]
pub struct Rules {
    rules: Vec<Rule>,
}

impl Rules {
    pub fn add(&mut self, rule: Rule) {
        self.rules.push(rule);
    }

    /// One rewrite at the root of `t` by the first live rule that matches.
    pub fn step(&self, store: &mut Store, facts: &Facts, t: T) -> Option<T> {
        self.step_reading(store, facts, t, &mut Vec::new())
    }

    fn step_reading(&self, store: &mut Store, facts: &Facts, t: T, reads: &mut Vec<Key>) -> Option<T> {
        self.rules.iter().filter(|r| !facts.is_retired(r.term)).find_map(|r| {
            let binds = r.matches_reading(store, facts, t, reads)?;
            Some(substitute(store, r.replacement, &binds))
        })
    }

    /// Rewrites `t` bottom-up to a normal form, spending at most `budget` rewrites. The
    /// budget is the termination fact: when it runs out the term is left as it is.
    pub fn rewrite(&self, store: &mut Store, facts: &Facts, t: T, budget: &mut usize) -> T {
        self.rewrite_reading(store, facts, t, budget, &mut Vec::new())
    }

    /// `rewrite`, recording in `reads` every fact a guard relied on.
    pub fn rewrite_reading(&self, store: &mut Store, facts: &Facts, t: T, budget: &mut usize, reads: &mut Vec<Key>) -> T {
        let mut at = self.rewrite_children(store, facts, t, budget, reads);
        while *budget > 0 {
            let Some(next) = self.step_reading(store, facts, at, reads) else { break };
            *budget -= 1;
            at = self.rewrite_children(store, facts, next, budget, reads);
        }
        at
    }

    /// Quoted terms are data, not code: rules never rewrite inside `(quote ...)`.
    fn rewrite_children(&self, store: &mut Store, facts: &Facts, t: T, budget: &mut usize, reads: &mut Vec<Key>) -> T {
        let Some(items) = store.items(t).map(<[T]>::to_vec) else {
            return t;
        };
        if items.first().is_some_and(|&h| store.is(h, "quote")) {
            return t;
        }
        let out: Vec<T> = items.into_iter().map(|i| self.rewrite_reading(store, facts, i, budget, reads)).collect();
        store.list(&out)
    }
}
