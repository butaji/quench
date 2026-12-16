//! Rules are terms (spec decision 16): `(rule pattern replacement)`. The pattern's holes carry
//! the guard as their signatures, so a rule's fact guard is part of the term, checked by
//! entailment when the rule is matched, never in the code it produces.

use quench_lifetime::lifetime::Regions;

use crate::{Deps, Head, SigId, TermId, Terms};

/// What a match bound: one term per hole, and the observed dependencies the guard relied on.
#[derive(Default)]
pub struct Bindings {
    holes: Vec<Option<TermId>>,
    pub deps: Deps,
}

impl Bindings {
    pub fn get(&self, hole: u32) -> Option<TermId> {
        self.holes.get(hole as usize).copied().flatten()
    }

    fn bind(&mut self, hole: u32, term: TermId) -> bool {
        let index = hole as usize;
        if self.holes.len() <= index {
            self.holes.resize(index + 1, None);
        }
        match self.holes[index] {
            Some(bound) => bound == term,
            None => {
                self.holes[index] = Some(term);
                true
            }
        }
    }
}

/// `pattern` matches `term`, binding into `bindings`.
pub fn matches(
    terms: &Terms,
    regions: &Regions,
    pattern: TermId,
    term: TermId,
    bindings: &mut Bindings,
) -> bool {
    if terms.head_of(pattern) == Head::HOLE {
        let facts = &terms.signature(term).output;
        if !facts.entails(&terms.signature(pattern).output, regions) {
            return false;
        }
        if let Some(deps) = facts.basis().deps() {
            bindings.deps = bindings.deps.union(deps);
        }
        return bindings.bind(terms.atom(pattern) as u32, term);
    }
    let (wanted, given) = (terms.children(pattern), terms.children(term));
    terms.head_of(pattern) == terms.head_of(term)
        && terms.atom(pattern) == terms.atom(term)
        && wanted.len() == given.len()
        && wanted
            .iter()
            .zip(given)
            .all(|(p, t)| matches(terms, regions, *p, *t, bindings))
}

/// `replacement` with its holes filled. A replacement node that states no signature takes the
/// signature of the term it replaces (`site`), so a rewrite never loses a fact.
pub fn instantiate(
    terms: &mut Terms,
    replacement: TermId,
    bindings: &Bindings,
    site: SigId,
) -> TermId {
    if terms.head_of(replacement) == Head::HOLE {
        return bindings
            .get(terms.atom(replacement) as u32)
            .expect("a replacement hole is bound by its pattern");
    }
    let children: Vec<TermId> = terms.children(replacement).to_vec();
    let filled: Vec<TermId> = children
        .iter()
        .map(|child| instantiate(terms, *child, bindings, SigId::ANY))
        .collect();
    let sig = match terms.sig_of(replacement) {
        SigId::ANY => site,
        stated => stated,
    };
    let (head, atom) = (terms.head_of(replacement), terms.atom(replacement));
    terms.make(head, atom, sig, &filled)
}
