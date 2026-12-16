//! Lazy rewrite sites (spec decisions 13, 20, 21). A site is a term the rules rewrite on its
//! first demand; it keeps the term it stands for (its original) and the residual. The facts the
//! rules' guards read are the site's dependencies: when one rises, the site retires and means
//! its original again, and its parent retires too only when the residual's signature differed
//! from the original's (the smallest enclosing term whose signature breaks).
//!
//! Termination is facts: the rewrite budget per site and the polyvariance cap (sites per
//! term) are facts of the term `core` of kinds `budget` and `variants`. Past the cap, the
//! term's sites share one residual (generalization).

use rustc_hash::FxHashMap;

use crate::fact::Key;
use crate::kernel::Machine;
use crate::sig::signature;
use crate::term::T;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Site(pub u32);

struct Cell {
    original: T,
    residual: Option<T>,
    parent: Option<Site>,
    /// `(site n generation)`: the site as a dependent of facts, fresh per installed residual
    /// (a retired dependent stays retired, so a reinstalled residual subscribes anew).
    name: T,
    generation: i64,
}

#[derive(Default)]
pub struct Sites {
    cells: Vec<Cell>,
    by_term: FxHashMap<T, Vec<Site>>,
    by_name: FxHashMap<T, Site>,
    /// How much of `Facts::retire_log` has been applied.
    applied: usize,
}

/// The fact `kind` of the term `core` as a count, or `default` until one is asserted.
fn limit(m: &mut Machine, kind: &str, default: usize) -> usize {
    let (core, kind) = (m.store.atom("core"), m.store.sym(kind));
    let fact = m.facts.get(core, kind).and_then(|v| m.store.as_int(v));
    fact.and_then(|n| usize::try_from(n).ok()).unwrap_or(default)
}

impl Sites {
    /// A site for `term` inside `parent`; past the polyvariance cap, an existing one.
    pub fn site(&mut self, m: &mut Machine, term: T, parent: Option<Site>) -> Site {
        let cap = limit(m, "variants", 8).max(1);
        let known = self.by_term.entry(term).or_default();
        if known.len() >= cap {
            return known[0];
        }
        let site = Site(u32::try_from(self.cells.len()).expect("site overflow"));
        known.push(site);
        let name = m.store.nil;
        self.cells.push(Cell { original: term, residual: None, parent, name, generation: 0 });
        site
    }

    pub fn original(&self, site: Site) -> T {
        self.cells[site.0 as usize].original
    }

    /// What the site means now: its residual, or its original before its first demand and
    /// after it retired.
    pub fn resolve(&self, site: Site) -> T {
        let cell = &self.cells[site.0 as usize];
        cell.residual.unwrap_or(cell.original)
    }

    /// The site's residual, rewriting it on first demand.
    pub fn demand(&mut self, m: &mut Machine, site: Site) -> T {
        self.demand_with(m, site).0
    }

    /// `demand`, with the facts the rewrite relied on when it rewrote now (`None` when the
    /// residual was already there), for a memo that stores them.
    pub fn demand_with(&mut self, m: &mut Machine, site: Site) -> (T, Option<Vec<Key>>) {
        self.apply_retirements(m);
        if let Some(residual) = self.cells[site.0 as usize].residual {
            return (residual, None);
        }
        let mut budget = limit(m, "budget", 4096);
        let mut reads = Vec::new();
        let original = self.original(site);
        let residual = m.rules.rewrite_reading(&mut m.store, &m.facts, original, &mut budget, &mut reads);
        self.install(m, site, residual, &reads);
        (residual, Some(reads))
    }

    /// Sets the site's residual (rewritten now or restored from a memo) and subscribes it to
    /// the facts it relied on.
    pub fn install(&mut self, m: &mut Machine, site: Site, residual: T, reads: &[Key]) {
        let cell = &mut self.cells[site.0 as usize];
        cell.generation += 1;
        let (index, generation) = (m.store.int(i64::from(site.0)), m.store.int(cell.generation));
        cell.name = m.store.app("site", &[index, generation]);
        cell.residual = Some(residual);
        self.by_name.insert(cell.name, site);
        for key in reads {
            m.facts.depend(*key, cell.name);
        }
    }

    /// Applies every retirement the facts logged since the last call; returns the retired
    /// sites, smallest first.
    pub fn apply_retirements(&mut self, m: &mut Machine) -> Vec<Site> {
        let log = m.facts.retire_log[self.applied..].to_vec();
        self.applied = m.facts.retire_log.len();
        let mut pending: Vec<Site> = log.iter().filter_map(|name| self.by_name.get(name).copied()).collect();
        let mut retired = Vec::new();
        while let Some(site) = pending.pop() {
            let (original, parent) = (self.original(site), self.cells[site.0 as usize].parent);
            let Some(residual) = self.cells[site.0 as usize].residual.take() else { continue };
            retired.push(site);
            if signature(m, residual) != signature(m, original) {
                pending.extend(parent);
            }
        }
        retired
    }
}
