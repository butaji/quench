//! The layout of a union's classes: the place of each field (`field_place`, `split_field`), the classes whose objects
//! carry a class word (`tagged`), and the reorder that puts the fields a union shares at one index in each class
//! (`align_fields`).
use super::*;

/// The classes whose objects carry their class in their first word: those of every union the
/// solved kinds hold, so a method call on the union reads it (sorted).
pub(in crate::aot::residual) fn tagged(
    functions: &[Option<FunctionKinds>],
    facts: &Facts,
) -> Vec<u32> {
    let mut classes: Vec<u32> = held_kinds(functions, facts)
        .filter_map(|kind| match kind {
            Val::Union(classes, _) => Some(classes.iter().copied()),
            _ => None,
        })
        .flatten()
        .collect();
    classes.sort_unstable();
    classes.dedup();
    classes
}

/// The decline of a union whose classes keep a field at different places (`Analysis::field_place`), which notes the
/// fact (`Analysis::split_fields`): the text is for the report alone.
const SPLIT_FIELDS: &str = "a union's field at different places";

/// Reorders the fields of the classes of each union the solved kinds hold, so a field all of a union's classes hold sits
/// at one index in each (`field_place`): the shared fields, by atom, lead every class's list and the rest keep their
/// order. A class keeps its size. Where the reorders leave a union misaligned (a class of two unions), the layout is kept.
pub(in crate::aot::residual) fn align_fields(
    facts: &mut Facts,
    functions: &[Option<FunctionKinds>],
) {
    let mut unions: Vec<Vec<u32>> = held_kinds(functions, facts)
        .filter_map(|kind| match kind {
            Val::Union(classes, _) => Some(classes.to_vec()),
            _ => None,
        })
        .collect();
    unions.sort_unstable();
    unions.dedup();
    let units = align_units(facts, &unions);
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
fn align_units(facts: &Facts, unions: &[Vec<u32>]) -> Vec<Vec<u32>> {
    let mut units = unions.to_vec();
    for classes in unions {
        for atom in held_atoms(facts, classes) {
            let holders: Vec<u32> = classes
                .iter()
                .copied()
                .filter(|class| facts.field(*class, atom).is_some())
                .collect();
            if holders.len() > 1 && holders.len() < classes.len() {
                units.push(holders);
            }
        }
    }
    units.sort_unstable();
    units.dedup();
    units
}

/// The atoms any of the `classes` holds a field of, sorted.
fn held_atoms(facts: &Facts, classes: &[u32]) -> Vec<u32> {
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
fn aligned(facts: &Facts, classes: &[u32]) -> bool {
    shared_atoms(facts, classes).iter().all(|atom| {
        let indices: Vec<usize> = classes
            .iter()
            .filter_map(|class| facts.field(*class, *atom).map(|(at, _)| at))
            .collect();
        indices.iter().min() == indices.iter().max()
    })
}

/// The atoms every one of the `classes` holds a field of, sorted.
fn shared_atoms(facts: &Facts, classes: &[u32]) -> Vec<u32> {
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

/// Moves the fields of `class` whose atoms are `shared` (sorted) to the front of its list, in atom order.
fn lead(facts: &mut Facts, class: u32, shared: &[u32]) {
    let Some(fields) = facts.classes.get_mut(class as usize) else {
        return;
    };
    let (mut lead, rest): (Vec<(u32, Val)>, Vec<(u32, Val)>) = fields
        .drain(..)
        .partition(|(atom, _)| shared.binary_search(atom).is_ok());
    lead.sort_unstable_by_key(|(atom, _)| *atom);
    fields.extend(lead.into_iter().chain(rest));
}

impl Analysis {
    /// The words an object of `class` begins with before its fields: its class word, if tagged.
    fn header(&self, class: u32) -> usize {
        usize::from(self.tagged.binary_search(&class).is_ok())
    }

    /// Whether objects of `class` carry their class word.
    pub(in crate::aot::residual) fn is_tagged(&self, class: u32) -> bool {
        self.header(class) == 1
    }

    /// The byte offset of field `index` of an object of `class`.
    pub(in crate::aot::residual) fn field_offset(&self, class: u32, index: usize) -> usize {
        (self.header(class) + index) * FIELD_BYTES
    }

    /// The bytes of an object of `class`.
    pub(in crate::aot::residual) fn object_bytes(&self, class: u32) -> usize {
        self.facts.size(class) + self.header(class) * FIELD_BYTES
    }

    /// The byte offset and kind of field `atom` of an object of one of `classes`: one place in
    /// every class, its kinds held alike.
    pub(in crate::aot::residual) fn field_place(
        &self,
        classes: &[u32],
        atom: u32,
    ) -> Result<(usize, Val), String> {
        let places = classes
            .iter()
            .map(|class| {
                self.facts
                    .field(*class, atom)
                    .map(|(index, kind)| (self.field_offset(*class, index), kind.clone()))
            })
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| format!("field {atom} of {classes:?} no store wrote"))?;
        let offset = places
            .first()
            .map(|(offset, _)| *offset)
            .ok_or("a field of no class")?;
        let kinds: Vec<Val> = places.iter().map(|(_, kind)| kind.clone()).collect();
        let kind = kinds.iter().fold(Val::Unset, |kind, part| kind.join(part));
        let one_place = places.iter().all(|(at, _)| *at == offset);
        if !(one_place && alike(&kinds, &kind)) {
            self.split_fields.set(true);
            return Err(SPLIT_FIELDS.to_string());
        }
        Ok((offset, kind))
    }

    /// The classes of a union that hold field `atom` and those that lack it and read `undefined` for it: no method, and
    /// no field of it on their prototype chain. `None` where every class holds it, or no class does.
    pub(in crate::aot::residual) fn split_field(
        &self,
        classes: &[u32],
        atom: u32,
    ) -> Option<(Vec<u32>, Vec<u32>)> {
        let (holders, absent): (Vec<u32>, Vec<u32>) = classes
            .iter()
            .partition(|class| self.facts.field(**class, atom).is_some());
        let undefined = absent.iter().all(|class| {
            self.facts.method(*class, atom).is_none() && !self.facts.inherits_field(*class, atom)
        });
        (!holders.is_empty() && !absent.is_empty() && undefined).then_some((holders, absent))
    }
}
