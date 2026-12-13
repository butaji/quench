//! Aligning the fields of the unions' classes: each field of a union keeps one place across its classes, and the
//! widths the classes share are the ones a read takes.
use super::*;

/// The fewest of a union's classes that share a field needing one place: a field one class holds is in place already.
const MIN_SHARING_CLASSES: usize = 2;

/// The decline of a union whose classes keep a field at different places (`Analysis::field_place`), which notes the
/// fact (`Analysis::split_fields`): the text is for the report alone.
pub(in crate::aot::residual) const SPLIT_FIELDS: &str = "a union's field at different places";

/// Reorders the fields of the classes of each union the solved kinds hold, so a field all of a union's classes hold sits
/// at one index in each (`field_place`): the shared fields, by atom, lead every class's list and the rest keep their
/// order. A class keeps its size. Where the reorders leave a union misaligned (a class of two unions), the layout is kept.
pub(in crate::aot::residual) fn align_fields(
    facts: &mut Facts,
    functions: &[Option<FunctionKinds>],
) {
    let mut unions: Vec<Vec<u32>> = held_kinds(functions, facts)
        .filter_map(|kind| match kind {
            Val::Union(classes, _) | Val::Dynamic(classes, _) => Some(classes.get().to_vec()),
            _ => None,
        })
        .collect();
    unions.sort_unstable();
    unions.dedup();
    let units = align_units(facts, &unions);
    for classes in &unions {
        widen_shared(facts, classes);
    }
    let misaligned: Vec<Vec<u32>> = units
        .iter()
        .filter(|classes| !aligned(facts, classes))
        .cloned()
        .collect();
    if misaligned.is_empty() {
        return;
    }
    let before = facts.clone();
    for classes in &misaligned {
        let shared = shared_atoms(facts, classes);
        for class in classes {
            lead(facts, *class, &shared);
        }
    }
    if units.iter().any(|classes| !aligned(facts, classes)) {
        *facts = before;
    }
}

/// The groups of classes a field must sit at one index in: each union, and each set of two or more of a union's classes
/// that hold a field only some of the union's classes hold (`split_field`), sorted and deduplicated.
pub(in crate::aot::residual) fn align_units(facts: &Facts, unions: &[Vec<u32>]) -> Vec<Vec<u32>> {
    let mut units = unions.to_vec();
    for classes in unions {
        for atom in held_atoms(facts, classes) {
            let holders: Vec<u32> = classes
                .iter()
                .copied()
                .filter(|class| facts.field(*class, atom).is_some())
                .collect();
            if holders.len() >= MIN_SHARING_CLASSES && holders.len() < classes.len() {
                units.push(holders);
            }
        }
    }
    units.sort_unstable();
    units.dedup();
    units
}

/// The atoms any of the `classes` holds a field of, sorted.
pub(in crate::aot::residual) fn held_atoms(facts: &Facts, classes: &[u32]) -> Vec<u32> {
    let mut atoms: Vec<u32> = classes
        .iter()
        .filter_map(|class| facts.classes.get(*class as usize))
        .flatten()
        .map(|(atom, _)| *atom)
        .collect();
    atoms.sort_unstable();
    atoms.dedup();
    atoms
}

/// Whether every field the `classes` share sits at one index in each of them.
pub(in crate::aot::residual) fn aligned(facts: &Facts, classes: &[u32]) -> bool {
    shared_atoms(facts, classes).iter().all(|atom| {
        let indices: Vec<usize> = classes
            .iter()
            .filter_map(|class| facts.field(*class, *atom).map(|(at, _)| at))
            .collect();
        indices
            .first()
            .is_none_or(|first| indices.iter().all(|index| index == first))
    })
}

/// The atoms every one of the `classes` holds a field of, sorted.
pub(in crate::aot::residual) fn shared_atoms(facts: &Facts, classes: &[u32]) -> Vec<u32> {
    let Some((first, rest)) = classes.split_first() else {
        return Vec::new();
    };
    let mut atoms: Vec<u32> = facts
        .classes
        .get(*first as usize)
        .into_iter()
        .flatten()
        .map(|(atom, _)| *atom)
        .filter(|atom| {
            rest.iter()
                .all(|class| facts.field(*class, *atom).is_some())
        })
        .collect();
    atoms.sort_unstable();
    atoms
}

/// Whether a field each class of a union holds as one of `kinds` can hold their join `joined` in every class: numbers
/// as the wider word, closures as the set's word, strings as the string value's word.
pub(in crate::aot::residual) fn widens(kinds: &[Val], joined: &Val) -> bool {
    let all = |test: fn(&Val) -> bool| kinds.iter().all(test) && test(joined);
    all(|kind| kind.rank().is_some())
        || all(|kind| kind.closures().is_some())
        || (kinds.iter().all(Val::string) && *joined == Val::Str)
}

/// Gives a field all of a union's `classes` hold the join of its kinds in each, so one read of the union finds one
/// representation (`alike`): an int32 in one class and a binary64 in another are both binary64; a closure in each, the
/// set of them (`widens`).
pub(in crate::aot::residual) fn widen_shared(facts: &mut Facts, classes: &[u32]) {
    for atom in shared_atoms(facts, classes) {
        let kinds: Vec<Val> = classes
            .iter()
            .filter_map(|class| facts.field(*class, atom))
            .map(|(_, kind)| *kind)
            .collect();
        let joined = kinds.iter().fold(Val::Unset, |joined, kind| {
            joined.join(kind, &facts.run.lattice)
        });
        if alike(&kinds, &joined) || !widens(&kinds, &joined) {
            continue;
        }
        for class in classes {
            let fields = facts.classes.get_mut(*class as usize).into_iter().flatten();
            for (_, kind) in fields.filter(|(held, _)| *held == atom) {
                *kind = joined;
            }
        }
    }
}

/// Moves the fields of `class` whose atoms are `shared` (sorted) to the front of its list, in atom order.
pub(in crate::aot::residual) fn lead(facts: &mut Facts, class: u32, shared: &[u32]) {
    let Some(fields) = facts.classes.get_mut(class as usize) else {
        return;
    };
    let (mut lead, rest): (Vec<(u32, Val)>, Vec<(u32, Val)>) = fields
        .drain(..)
        .partition(|(atom, _)| shared.binary_search(atom).is_ok());
    lead.sort_unstable_by_key(|(atom, _)| *atom);
    fields.extend(lead.into_iter().chain(rest));
}
