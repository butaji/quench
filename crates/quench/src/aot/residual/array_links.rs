//! The growing arrays a union holds, linked into groups whose members share one representation.

use super::heap::Facts;
use super::kinds::{FunctionKinds, Val};

/// Links the growing arrays a union holds: the sites of every `Val::Arrays` the kinds hold form one group, whose
/// members' values are their join, so each member's record holds the one representation a read through the union
/// takes. A group with a member no `push` or `new Array(n)` grows is left as it is: a union of it declines where it is
/// read (`union::union_site`).
pub(super) fn link_arrays(functions: &[Option<FunctionKinds>], facts: &mut Facts) {
    for group in groups(functions, facts) {
        link(facts, &group);
    }
}

/// The disjoint groups of sites the unions of `functions`' and `facts`' kinds form, each the merge of the unions
/// that share a site.
fn groups(functions: &[Option<FunctionKinds>], facts: &Facts) -> Vec<Vec<(u32, u32)>> {
    let held =
        super::union::held_kinds(functions, facts).chain(facts.grown.iter().map(|(_, kind)| kind));
    // Every point a union reaches holds it again: each distinct one links once.
    let mut unions: Vec<&[(u32, u32)]> = held
        .filter_map(|kind| match kind {
            Val::Arrays(sites) => Some(&sites[..]),
            _ => None,
        })
        .collect();
    unions.sort_unstable();
    unions.dedup();
    let mut groups: Vec<Vec<(u32, u32)>> = Vec::new();
    for sites in unions {
        // The groups are disjoint: those `sites` meets merge with it into one.
        let (linked, apart): (Vec<_>, Vec<_>) = groups
            .into_iter()
            .partition(|other| other.iter().any(|site| sites.contains(site)));
        let mut group: Vec<(u32, u32)> = linked
            .into_iter()
            .flatten()
            .chain(sites.iter().copied())
            .collect();
        group.sort_unstable();
        group.dedup();
        groups = apart;
        groups.push(group);
    }
    groups
}

/// Links `group`: its members' values become their join, unless a member is no growing array.
fn link(facts: &mut Facts, group: &[(u32, u32)]) {
    // An empty literal no store reaches grows as a union member: its record is the growing layout, holding no value.
    for site in group {
        let empty = facts.grown(*site).is_none()
            && facts.element(*site, 0).is_none()
            && !facts.sized.iter().any(|(at, _)| at == site);
        if empty {
            facts.push(*site, &Val::Unset);
        }
    }
    if group.iter().any(|site| facts.grown(*site).is_none()) {
        return;
    }
    let joined = group
        .iter()
        .filter_map(|site| facts.grown(*site).cloned())
        .fold(Val::Unset, |joined, kind| joined.join(&kind));
    for site in group {
        facts.set_grown(*site, &joined);
    }
}
