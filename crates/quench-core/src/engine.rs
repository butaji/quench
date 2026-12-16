//! The one rewrite engine (spec decisions 16, 20, 21). It rewrites a site on its first demand
//! (laziness at every level), records the dependencies the rules' guards relied on, retires the
//! smallest site whose signature a changed dependency breaks, and stops rewriting when a budget
//! fact is reached, leaving the residual as it is (generalization), so it always terminates.

use std::collections::HashMap;

use quench_lifetime::lifetime::Regions;

use crate::reactive::{Dependent, Graph};
use crate::rule::{Bindings, instantiate, matches};
use crate::{DepId, Deps, Head, TermId, Terms};

/// The budget facts that bound rewriting: rewrite steps per site, and residuals per term (the
/// polyvariance cap).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    pub steps: u32,
    pub variants: u32,
}

impl Default for Budget {
    fn default() -> Self {
        Self {
            steps: 4096,
            variants: 8,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CellId(pub u32);

/// A site: the term it stands for, its residual once demanded, and its enclosing site.
struct Cell {
    original: TermId,
    residual: Option<TermId>,
    parent: Option<CellId>,
}

pub struct Engine {
    pub terms: Terms,
    pub regions: Regions,
    pub budget: Budget,
    rules: HashMap<Head, Vec<TermId>>,
    cells: Vec<Cell>,
    sites: HashMap<TermId, Vec<CellId>>,
    graph: Graph,
}

impl Engine {
    pub fn new(terms: Terms, regions: Regions) -> Self {
        let (budget, rules, cells, sites) = (
            Budget::default(),
            HashMap::new(),
            Vec::new(),
            HashMap::new(),
        );
        Self {
            terms,
            regions,
            budget,
            rules,
            cells,
            sites,
            graph: Graph::default(),
        }
    }

    /// Enables `rule`, a `(rule pattern replacement)` term.
    pub fn enable(&mut self, rule: TermId) {
        assert_eq!(
            self.terms.head_of(rule),
            Head::RULE,
            "only a rule term is a rule"
        );
        let pattern = self.terms.children(rule)[0];
        self.rules
            .entry(self.terms.head_of(pattern))
            .or_default()
            .push(rule);
    }

    /// A lazily rewritten site for `term` inside `parent`. Past the polyvariance cap, the term's
    /// sites share one residual.
    pub fn site(&mut self, term: TermId, parent: Option<CellId>) -> CellId {
        let known = self.sites.entry(term).or_default();
        if known.len() as u32 >= self.budget.variants {
            return known[0];
        }
        let cell = CellId(self.cells.len() as u32);
        known.push(cell);
        self.cells.push(Cell {
            original: term,
            residual: None,
            parent,
        });
        cell
    }

    /// The `(link)` term that stands for `cell` inside other terms.
    pub fn link(&mut self, cell: CellId) -> TermId {
        let sig = self.terms.sig_of(self.cells[cell.0 as usize].original);
        self.terms.make(Head::LINK, u64::from(cell.0), sig, &[])
    }

    /// The site's residual, rewriting it on first demand.
    pub fn demand(&mut self, cell: CellId) -> TermId {
        if let Some(residual) = self.cells[cell.0 as usize].residual {
            return residual;
        }
        let (mut steps, mut deps) = (self.budget.steps, Deps::default());
        let residual = self.normalize(self.cells[cell.0 as usize].original, &mut steps, &mut deps);
        self.graph.subscribe(&deps, Dependent(cell.0));
        self.cells[cell.0 as usize].residual = Some(residual);
        residual
    }

    /// What the site means now: its residual, or its original once retired or not yet demanded.
    pub fn resolve(&self, cell: CellId) -> TermId {
        let cell = &self.cells[cell.0 as usize];
        cell.residual.unwrap_or(cell.original)
    }

    /// `dep` changed: each site relying on it goes back to its original meaning, and its parent
    /// too when the retired residual's signature differs from the original's.
    pub fn retire(&mut self, dep: DepId) -> Vec<CellId> {
        let mut retired = Vec::new();
        let mut pending: Vec<CellId> = self
            .graph
            .change(dep)
            .into_iter()
            .map(|Dependent(cell)| CellId(cell))
            .collect();
        while let Some(cell) = pending.pop() {
            let site = &mut self.cells[cell.0 as usize];
            let Some(residual) = site.residual.take() else {
                continue;
            };
            retired.push(cell);
            let changed = self.terms.sig_of(residual) != self.terms.sig_of(site.original);
            pending.extend(site.parent.filter(|_| changed));
        }
        retired
    }

    /// Rewrites innermost first until no rule applies or `steps` runs out.
    fn normalize(&mut self, term: TermId, steps: &mut u32, deps: &mut Deps) -> TermId {
        let children: Vec<TermId> = self.terms.children(term).to_vec();
        let rewritten: Vec<TermId> = children
            .iter()
            .map(|child| self.normalize(*child, steps, deps))
            .collect();
        let mut term = if rewritten == children {
            term
        } else {
            self.terms.with_children(term, &rewritten)
        };
        while *steps > 0 {
            let Some(next) = self.step(term, deps) else {
                break;
            };
            *steps -= 1;
            term = self.normalize(next, steps, deps);
        }
        term
    }

    /// One rewrite at the root of `term` by the first enabled rule that matches.
    fn step(&mut self, term: TermId, deps: &mut Deps) -> Option<TermId> {
        let rules = self.rules.get(&self.terms.head_of(term))?.clone();
        for rule in rules {
            let (pattern, replacement) =
                (self.terms.children(rule)[0], self.terms.children(rule)[1]);
            let mut bindings = Bindings::default();
            if matches(&self.terms, &self.regions, pattern, term, &mut bindings) {
                *deps = deps.union(&bindings.deps);
                let site = self.terms.sig_of(term);
                return Some(instantiate(&mut self.terms, replacement, &bindings, site));
            }
        }
        None
    }
}
