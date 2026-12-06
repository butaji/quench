//! Fields of the classes of a union in a residual program (`union`): the kind of a field a union reads, the
//! join a store writes into the classes, and the places a class's fields take (`Analysis::field_place`).
use super::*;

/// The kind of field `atom` of an object of one of `classes`: their method's closure, picked at
/// the call (`Val::Method`), where a class holds it on its prototype chain and no field shadows it;
/// a class with neither method nor field reads `undefined`, and its call throws (`targets`), unless
/// `Object.prototype` holds the name `name`. Else the join of the field's kinds (`field_place`
/// fixes it at one place at the emit).
pub(in crate::aot::residual) fn load_field(
    facts: &Facts,
    classes: &[u32],
    atom: u32,
    name: Option<&str>,
) -> Result<Val, String> {
    let methods = classes
        .iter()
        .filter(|class| facts.method(**class, atom).is_some())
        .count();
    let fields = classes
        .iter()
        .filter(|class| facts.field(**class, atom).is_some())
        .count();
    let builtin = name.is_some_and(object_prototype_has);
    match (methods, fields) {
        (0, _) => Ok(own_fields(facts, classes, atom)),
        (all, 0) if all == classes.len() => Ok(Val::Method(atom)),
        // A chain a later store links (`Facts::protos`) may give the rest the method: nothing until the stores settle.
        (_, 0) if !facts.settled() => Ok(Val::Unset),
        (_, 0)
            if !builtin
                && classes
                    .iter()
                    .all(|class| no_field_on_chain(facts, *class, atom)) =>
        {
            Ok(Val::Method(atom))
        }
        _ => Err(format!(
            "a field of a union that {methods} of its {} classes hold as a method and {fields} as a field (atom {atom})",
            classes.len()
        )),
    }
}

/// The join of the kinds of the fields `atom` the classes hold, each class's own (`Facts::field`).
fn own_fields(facts: &Facts, classes: &[u32], atom: u32) -> Val {
    let held = classes
        .iter()
        .any(|class| facts.field(*class, atom).is_some());
    classes
        .iter()
        .fold(Val::Unset, |kind, class| match facts.field(*class, atom) {
            Some((_, field)) => kind.join(field),
            // A class lacking the field reads `undefined` where it has no field of it on its chain (`split_field`).
            None if held && !facts.inherits_field(*class, atom) => kind.join(&Val::Undefined),
            None => kind,
        })
}

/// Whether `class` reads `atom` as a method or as no field on its chain: a class with no method (`targets`' `Throws`)
/// must hold no field of it, which would shadow or be the read.
fn no_field_on_chain(facts: &Facts, class: u32, atom: u32) -> bool {
    facts.method(class, atom).is_some() || !facts.inherits_field(class, atom)
}

/// Joins a field store's `value` into field `atom` of each of `classes`, and each class's kind of the field into the
/// others': a field a union writes is one kind in every class, so the store and any read through the union is one
/// place of one representation (`Analysis::field_place`).
pub(in crate::aot::residual) fn store_field(
    facts: &mut Facts,
    classes: &[u32],
    atom: u32,
    value: &Val,
) {
    let joined = classes
        .iter()
        .filter_map(|class| facts.field(*class, atom).map(|(_, kind)| kind.clone()))
        .fold(value.clone(), |joined, kind| joined.join(&kind));
    for class in classes {
        facts.store_field(*class, atom, &joined);
    }
}

/// The decline of a union whose classes keep a field at different places (`Analysis::field_place`), which notes the
/// fact (`Analysis::split_fields`): the text is for the report alone.
const SPLIT_FIELDS: &str = "a union's field at different places";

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
