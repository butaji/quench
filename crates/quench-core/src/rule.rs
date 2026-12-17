//! Rule: pattern + fact guard + replacement, all terms.
//!
//! `(rule name pattern replacement (guard (?x kind bound) ...))`. Symbols starting with `?`
//! in the pattern bind subterms; the guard holds when every bound subterm's fact of `kind` is
//! known and sits under `bound`. A literal number is its own fact. Macros, PE steps,
//! optimizations, lowering and printers are all rules run by `Rules::rewrite`; a rule is a
//! term, so it can retire like any other dependent when a fact it rested on rises.

use rustc_hash::FxHashMap;

use crate::domain::Domain;
use crate::fact;
use crate::kernel::Machine;
use crate::term::{NodeRef, Store, Sym, T};

pub type Bindings = FxHashMap<Sym, T>;

pub struct Rule {
    /// The rule's own term: its identity for retirement.
    pub term: T,
    pattern: T,
    replacement: T,
    /// `(variable, kind (a symbol term), bound)`.
    guard: Vec<(Sym, T, T)>,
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
    pub fn matches(&self, m: &mut Machine, t: T) -> Option<Bindings> {
        let mut binds = Bindings::default();
        if !pattern_match(&m.store, self.pattern, t, &mut binds) {
            return None;
        }
        let holds = self.guard.iter().all(|&(var, kind, bound)| {
            binds.get(&var).is_some_and(|&v| fact_under(m, v, kind, bound))
        });
        holds.then_some(binds)
    }
}

fn parse_guard(store: &Store, g: T) -> Option<Vec<(Sym, T, T)>> {
    let items = store.items(g)?;
    if !store.is(*items.first()?, "guard") {
        return None;
    }
    items[1..]
        .iter()
        .map(|&c| match store.items(c)? {
            &[var, kind, bound] if store.as_sym(kind).is_some() => Some((store.as_sym(var)?, kind, bound)),
            _ => None,
        })
        .collect()
}

fn fact_under(m: &mut Machine, v: T, kind: T, bound: T) -> bool {
    let known = match m.store.node(v) {
        NodeRef::Int(_) | NodeRef::F64(_) => Some(v),
        _ => m.fact_get(v, kind),
    };
    known.is_some_and(|k| fact::below(m, kind, k, bound))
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

/// Rewrites `t` with the rules of `m`. The rule set is taken out of `m` while it runs, so guards
/// can read the facts of `m`.
pub fn rewrite(m: &mut Machine, t: T, budget: &mut usize) -> T {
    let rules = std::mem::take(&mut m.rules);
    let out = rules.rewrite_at(m, t, budget);
    m.rules = rules;
    out
}

impl Rules {
    pub fn add(&mut self, rule: Rule) {
        self.rules.push(rule);
    }

    /// The rule terms, in order: each reads back as the same rule (`Rule::parse`).
    pub fn terms(&self) -> impl Iterator<Item = T> + '_ {
        self.rules.iter().map(|r| r.term)
    }

    /// Every term the rules hold (see `Machine::roots`).
    pub fn roots(&self, out: &mut Vec<T>) {
        for rule in &self.rules {
            out.extend([rule.term, rule.pattern, rule.replacement]);
            out.extend(rule.guard.iter().flat_map(|g| [g.1, g.2]));
        }
    }

    /// One rewrite at the root of `t` by the first live rule that matches.
    fn step(&self, m: &mut Machine, t: T) -> Option<T> {
        for r in &self.rules {
            if m.facts.is_retired(r.term) {
                continue;
            }
            if let Some(binds) = r.matches(m, t) {
                return Some(substitute(&mut m.store, r.replacement, &binds));
            }
        }
        None
    }

    /// Rewrites `t` bottom-up to a normal form, spending at most `budget` rewrites. The
    /// budget is the termination fact: when it runs out the term is left as it is.
    fn rewrite_at(&self, m: &mut Machine, t: T, budget: &mut usize) -> T {
        let mut at = self.rewrite_children(m, t, budget);
        while *budget > 0 {
            let Some(next) = self.step(m, at) else { break };
            *budget -= 1;
            at = self.rewrite_children(m, next, budget);
        }
        at
    }

    /// Quoted terms are data, not code: rules never rewrite inside `(quote ...)`.
    fn rewrite_children(&self, m: &mut Machine, t: T, budget: &mut usize) -> T {
        let Some(items) = m.store.items(t).map(<[T]>::to_vec) else {
            return t;
        };
        if items.first().is_some_and(|&h| m.store.is(h, "quote")) {
            return t;
        }
        let out: Vec<T> = items.into_iter().map(|i| self.rewrite_at(m, i, budget)).collect();
        m.store.list(&out)
    }
}
