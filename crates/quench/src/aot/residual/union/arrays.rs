//! Growing arrays of a union: the array sites a union's members share, and whether a kind's parts are held alike.
use super::*;

/// Whether each of `parts` is held as `whole` is: its numeric rank, or a pointer (`undefined` among maybe-`undefined`
/// objects their 0).
pub(in crate::aot::residual) fn alike(parts: &[Val], whole: &Val) -> bool {
    parts.iter().all(|part| {
        *part == Val::Unset
            || same_kind(part, whole)
            // A hole of `new Array(n)` among objects is their word 0 (`Emitter::holes`).
            || (*part == Val::Undefined && whole.holds_undefined())
            || holed(part, whole)
    })
}

/// Whether `part` is held as `whole` is without a hole: the same numeric rank, a pointer among pointers, a boolean
/// among booleans, or the same whole value.
pub(in crate::aot::residual) fn same_kind(part: &Val, whole: &Val) -> bool {
    (part.rank().is_some() && part.rank() == whole.rank())
        || (part.is_pointer() && whole.is_pointer())
        || (*part == Val::Boolean && *whole == Val::Boolean)
        || (part.whole() && part == whole)
}

/// Whether `part` is held as the hole-carrying `whole` is: an int32 or `undefined` of an `Optional`, a binary64 or
/// `undefined` of a `NumberOptional`, each a binary64 with its hole NaN.
pub(in crate::aot::residual) fn holed(part: &Val, whole: &Val) -> bool {
    match whole {
        Val::Optional(..) => {
            part.rank() == Some(super::super::kinds::RANK_INT32)
                || matches!(part, Val::Undefined | Val::Optional(..))
        }
        Val::NumberOptional(_) => {
            part.rank().is_some()
                || matches!(
                    part,
                    Val::Undefined | Val::Optional(..) | Val::NumberOptional(_)
                )
        }
        _ => false,
    }
}

/// Every kind the solved functions and the facts hold, except the values the growing arrays hold (`Facts::grown`).
pub(in crate::aot::residual) fn held_kinds<'a>(
    functions: &'a [Option<FunctionKinds>],
    facts: &'a Facts,
) -> impl Iterator<Item = &'a Val> + 'a {
    let kinds = functions.iter().flatten().flat_map(|kinds| {
        kinds
            .params
            .iter()
            .chain([&kinds.this, &kinds.returns])
            .chain(kinds.states.values())
    });
    let held = facts
        .classes
        .iter()
        .chain(&facts.methods)
        .flatten()
        .map(|(_, kind)| kind)
        .chain(facts.arrays.iter().flat_map(|(_, elements)| elements))
        .chain(facts.env.iter().flatten());
    kinds.chain(held)
}

/// Each distinct one of `unions` once, at its last place. Linking a union moves its group to the end of the groups,
/// so a group's place is that of its last union, and a union met again changes no group: the links and their order
/// are those of `unions` whole.
pub(in crate::aot::residual) fn last_distinct<T: PartialEq>(unions: Vec<T>) -> Vec<T> {
    let mut kept: Vec<T> = Vec::new();
    for union in unions.into_iter().rev() {
        if !kept.contains(&union) {
            kept.push(union);
        }
    }
    kept.reverse();
    kept
}

/// Links the growing arrays a union holds: the sites of every union of arrays the kinds hold (`array_union`) form one
/// group, whose members' values are their join, so each member's record holds the one representation a read through
/// the union takes. A member no `push` or `new Array(n)` grows takes the growing layout, holding its elements.
pub(in crate::aot::residual) fn link_arrays(
    functions: &[Option<FunctionKinds>],
    facts: &mut Facts,
) {
    let union_of = |kind: &Val| array_union(kind).map(|sites| sites.to_vec());
    // `held_kinds`' order, with each function's states read from the unions its solve took of them.
    let mut unions: Vec<Vec<(u32, u32)>> = Vec::new();
    for kinds in functions.iter().flatten() {
        let signature = kinds.params.iter().chain([&kinds.this, &kinds.returns]);
        unions.extend(signature.filter_map(union_of));
        unions.extend(kinds.state_unions.iter().map(|sites| sites.to_vec()));
    }
    let held = held_kinds(&[], facts).chain(facts.grown.iter().map(|(_, kind)| kind));
    unions.extend(held.filter_map(union_of));
    for group in linked_groups(unions)
        .into_iter()
        .filter(|group| group.len() > 1)
    {
        share_growth(facts, &group);
    }
}

/// The groups of sites the unions link: those sharing a site form one group, each sorted and without repeats.
pub(in crate::aot::residual) fn linked_groups(
    unions: Vec<Vec<(u32, u32)>>,
) -> Vec<Vec<(u32, u32)>> {
    let mut groups: Vec<Vec<(u32, u32)>> = Vec::new();
    for sites in last_distinct(unions) {
        let mut group = sites;
        groups.retain(|other| {
            let linked = other.iter().any(|site| group.contains(site));
            if linked {
                group.extend(other.iter().copied());
            }
            !linked
        });
        group.sort_unstable();
        group.dedup();
        groups.push(group);
    }
    groups
}

/// Gives each array of a linked group the growing layout, and the join of their values as the one the group reads.
pub(in crate::aot::residual) fn share_growth(facts: &mut Facts, group: &[(u32, u32)]) {
    // A literal no push grows grows as a union member: its record is the growing layout, holding its elements.
    for site in group {
        if facts.grown(*site).is_none() {
            let values = facts.values(*site);
            facts.push(*site, &values);
        }
    }
    let joined = group
        .iter()
        .filter_map(|site| facts.grown(*site).cloned())
        .fold(Val::Unset, |joined, kind| {
            joined.join(&kind, &facts.run.lattice)
        });
    for site in group {
        facts.set_grown(*site, &joined);
    }
}
