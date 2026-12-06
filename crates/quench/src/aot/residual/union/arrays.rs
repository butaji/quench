//! Growing arrays of a union in a residual program (`union`): the arrays a union's sites link, the values
//! their members hold, and the element a masked index reads.
use super::*;

/// The kind of an element of the array literal built at `site` read at an index in `0..=mask`:
/// the join of those elements, which must be held alike (one numeric rank, or pointers); the
/// literal must hold more than `mask` elements, so the read needs no bounds test.
pub(in crate::aot::residual) fn masked_element(
    cx: &Context<'_>,
    site: (u32, u32),
    mask: u32,
) -> Result<Val, String> {
    let length = super::super::heap::literal_length(cx.bodies, cx.facts, site).unwrap_or(0);
    if mask as usize >= length {
        return Err("an element at a masked index past its array literal".into());
    }
    let elements: Vec<Val> = (0..=mask as usize)
        .map(|index| cx.facts.element(site, index).cloned().unwrap_or(Val::Unset))
        .collect();
    let kind = elements
        .iter()
        .fold(Val::Unset, |kind, element| kind.hull(element));
    alike(&elements, &kind)
        .then_some(kind)
        .ok_or_else(|| "array elements held unlike".into())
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

/// Links the growing arrays a union holds: the sites of every `Val::Arrays` the kinds hold form one group, whose
/// members' values are their join, so each member's record holds the one representation a read through the union
/// takes. A group with a member no `push` or `new Array(n)` grows is left as it is: a union of it declines where it is
/// read (`union_site`).
pub(in crate::aot::residual) fn link_arrays(
    functions: &[Option<FunctionKinds>],
    facts: &mut Facts,
) {
    for group in link_groups(functions, facts) {
        join_group(facts, &group);
    }
}

/// The groups of growing-array sites the unions the kinds hold link, each sorted and deduplicated: a union joins the
/// groups it shares a site with (`link_arrays`).
fn link_groups(functions: &[Option<FunctionKinds>], facts: &Facts) -> Vec<Vec<(u32, u32)>> {
    let union_of = |kind: &Val| match kind {
        Val::Arrays(sites) => Some(sites.get().to_vec()),
        _ => None,
    };
    // `held_kinds`' order, with each function's states read from the unions its solve took of them.
    let mut unions: Vec<Vec<(u32, u32)>> = Vec::new();
    for kinds in functions.iter().flatten() {
        let signature = kinds.params.iter().chain([&kinds.this, &kinds.returns]);
        unions.extend(signature.filter_map(union_of));
        unions.extend(kinds.state_unions.iter().map(|sites| sites.to_vec()));
    }
    let held = held_kinds(&[], facts).chain(facts.grown.iter().map(|(_, kind)| kind));
    unions.extend(held.filter_map(union_of));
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

/// Joins the values of one linked group of growing arrays: an empty member grows as the union's layout, holding no
/// value; where every member is grown, each takes the join of their values.
fn join_group(facts: &mut Facts, group: &[(u32, u32)]) {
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

/// The site a union of growing arrays reads and stores through: its first member, whose values the group shares. A
/// member that is no growing array declines (its records differ in layout).
pub(in crate::aot::residual) fn union_site(
    facts: &Facts,
    sites: &[(u32, u32)],
) -> Result<(u32, u32), String> {
    match sites.first() {
        Some(first) if sites.iter().all(|site| facts.grown(*site).is_some()) => Ok(*first),
        _ => Err(format!("arrays of different layouts {sites:?}")),
    }
}

/// The join of the values of every member of a union of growing arrays.
pub(in crate::aot::residual) fn union_values(
    facts: &Facts,
    sites: &[(u32, u32)],
) -> Result<Val, String> {
    union_site(facts, sites)?;
    Ok(sites
        .iter()
        .filter_map(|site| facts.grown(*site))
        .fold(Val::Unset, |joined, kind| joined.join(kind)))
}
