//! The abstract VM's keyed access: a Number key reads and writes a site's elements (`undefined`
//! and `null` their own atoms). A known nonnumeric string names its own cell. Any other
//! key may name any property, so a store of one joins a cell every read of the site sees
//! (`ANY_KEY`), and a read of one joins every cell along the chain, with any value for what the
//! realm holds there.

use crate::staged::abstract_half::AbstractHalf;
use super::abstract_bindings::Stored;
use super::abstract_frame::{AbstractFrame, Access, Effect, Slot};
use super::abstract_objects::{Position, records, undefined};
use super::abstract_program::Location;
use super::abstract_realm::{Parent, parent_of};
use super::abstract_stage::{Abstract, AbstractValue, Site};
use crate::bytecode::{Atom, Operand, Register};
use crate::typed_ir::{Lattice, Type};

/// The cell key of what stores of keys the solve does not know wrote: every read of the site
/// joins it.
pub const ANY_KEY: Atom = Atom::from_raw(u32::MAX - 1);

enum KeyWrite {
    Named(Atom),
    Element { bounded: bool },
}

/// The keys that name elements: Numbers and BigInts.
fn index() -> Type {
    Type::NUMBER.join(Type::language(crate::ValueType::BigInt))
}

/// Direct field atoms and bracket strings use the same spelling rule.
fn numeric_spelling(name: &str) -> bool {
    name.parse::<f64>().is_ok()
}

/// Intern literal keys alongside the program atoms so a named and a keyed
/// access to the same property share a cell. Numeric spellings alias an
/// element only under string coercion. Keys are by global text id (`texts`,
/// the set's table), so a string of any file of the set names its atom.
#[cold]
pub(super) fn string_keys(
    texts: &[Option<std::rc::Rc<str>>],
    key_rule: crate::bytecode::KeyRule,
    names: &mut Vec<std::rc::Rc<str>>,
) -> Vec<Option<Atom>> {
    use std::collections::HashMap;
    let mut atoms: HashMap<_, _> = names.iter().cloned().zip(0u32..).collect();
    let mut keys = vec![None; texts.len()];
    for (key, text) in keys.iter_mut().zip(texts) {
        let Some(text) = text else {
            continue;
        };
        if key_rule == crate::bytecode::KeyRule::CoerceToString && numeric_spelling(text) {
            continue;
        }
        let atom = atoms.entry(text.clone()).or_insert_with(|| {
            names.push(text.clone());
            (names.len() - 1) as u32
        });
        *key = Some(Atom::from_raw(*atom));
    }
    keys
}

impl Abstract {
    pub(in crate::staged) fn aliases_elements(&self, atom: Atom) -> bool {
        self.objects.names.get(atom.index()).is_some_and(|name| {
            !self.typed_keys() && numeric_spelling(name)
        })
    }

    /// String coercion of a primitive numeric key cannot invoke guest
    /// code. Typed tables instead reject NaN at the store.
    pub(in crate::staged) fn plain_element_key(&self, ty: Type) -> bool {
        ty.is_int32() || (!self.typed_keys() && ty != Type::NEVER && ty.is_subtype(index()))
    }

    /// An unknown spelling requires the general access even if the other
    /// alternatives all name known properties.
    #[cold]
    fn string_keys(&self, key: Slot) -> Option<smallvec::SmallVec<[Atom; 1]>> {
        if !key.ty.is_subtype(Type::language(crate::ValueType::String)) {
            return None;
        }
        let mut atoms = smallvec::SmallVec::new();
        for &index in self.string_indices(&key.value)? {
            let atom = self.objects.string_key(index)?;
            if atoms.last() != Some(&atom) {
                atoms.push(atom);
            }
        }
        Some(atoms)
    }

    /// The one interned name a definition can install without coercing a key.
    pub(super) fn property_atom(&self, key: Slot) -> Option<Atom> {
        single_atom(&self.string_keys(key)?)
    }

    /// JS presence is independent of the stored value (even undefined).
    /// A possible write rules out a miss without proving a hit.
    pub(super) fn membership(
        &mut self, base: Slot, key: Slot, stored: &[Stored], pc: u32,
    ) -> Option<bool> {
        use crate::vm::native_rows::{Holder, object_prototype_has};
        if !self.closed() || self.typed_keys() {
            return None;
        }
        let atom = self.property_atom(key)?;
        let site = self.local_record(base)?;
        let parent = self.holder_site(Holder::ObjectPrototype);
        self.watch(Location::Object(parent));
        self.watch_field(site, atom);
        self.plain_indexed_literal(site)?;
        if !self.data_field(site, atom) || self.aliases_elements(atom) {
            return None;
        }
        if self.objects.definite(site, atom) || self.proven_field(site, atom, stored) {
            return Some(true);
        }
        let name = self.objects.names.get(atom.index())?;
        if object_prototype_has(name) {
            return None;
        }
        // The heap joins writes across the whole solve. Later writes
        // cannot reach this point in a single-entry prefix.
        let absent = !self.objects.cells.contains_key(&(site, atom))
            || (self.initially_empty_record(site)
                && self.precedes_write(Location::Field(site, atom), pc));
        absent.then_some(false)
    }

    #[cold]
    pub(super) fn read_key(
        &mut self,
        base: Slot,
        key: Slot,
        stored: &[Stored],
    ) -> (Slot, Option<Atom>) {
        if let Some(atom) = self.index_field(base, key) {
            return (self.read_field(base, atom, stored), Some(atom));
        }
        let Some(atoms) = self.string_keys(key) else {
            return (self.general_key(base, key, stored), None);
        };
        let read = atoms.iter().fold(Slot::UNSET, |read, &atom| {
            let one = self.read_field(base, atom, stored);
            read.join(self, one)
        });
        (read, single_atom(&atoms))
    }

    fn general_key(&mut self, base: Slot, key: Slot, stored: &[Stored]) -> Slot {
        if let Some(read) = self.view_read(base, key) {
            return read;
        }
        if !key.ty.is_subtype(index().join(Type::NULLISH)) {
            return self.any_property(base);
        }
        let mut read = match key.ty.is_subtype(Type::NULLISH) {
            true => Slot::UNSET,
            false => self.element_at(base, key),
        };
        if !key.ty.is_subtype(index()) {
            for atom in self.objects.nullish {
                let named = self.read_field(base, atom, stored);
                read = read.join(self, named);
            }
        }
        read
    }

    /// Write every possible cell, retaining a wildcard for unknown properties.
    #[cold]
    pub fn keyed_store(&mut self, base: Slot, key: Slot, value: Slot) {
        self.write_key(base, key, value);
    }

    /// Record the proof before the write can change the receiver's shape.
    fn write_key(&mut self, base: Slot, key: Slot, value: Slot) -> KeyWrite {
        if let Some(atoms) = self.string_keys(key) {
            for &atom in &atoms {
                self.named_store(base, atom, value);
            }
            return single_atom(&atoms).map_or(KeyWrite::Element { bounded: false }, KeyWrite::Named);
        }
        let bounded = self.within_elements(base, key);
        if !bounded {
            self.holed(base);
        }
        // A typed nil key raises before it can write a property. Under
        // string coercion the same key can instead name "undefined".
        let key = self.normal_access(key, crate::ValueType::Undefined);
        if key.ty == Type::NEVER {
            return KeyWrite::Element { bounded: false };
        }
        if key.ty.is_subtype(index()) {
            self.store_index(base, key, value);
            if let Some(atom) = self.index_field(base, key) {
                return KeyWrite::Named(atom);
            }
        } else {
            self.named_store(base, ANY_KEY, value);
        }
        KeyWrite::Element { bounded }
    }

    /// Any property of `base`: every cell of its sites and of what they link to, and any value the
    /// realm holds at the chain's end.
    #[cold]
    fn any_property(&mut self, base: Slot) -> Slot {
        if !self.typed_keys() && !self.objects.regexp_observed {
            self.objects.regexp_observed = true;
            self.changed(Location::RegExpState);
        }
        if base.ty.is_subtype(Type::NULLISH) {
            return Slot::UNSET;
        }
        if self.escaped() || !records(self, base) {
            return Slot::ANY;
        }
        let mut seen = Vec::new();
        let sites = self.sites(base.value).to_vec();
        sites.into_iter().fold(Slot::UNSET, |read, site| {
            let one = self.site_properties(site, &mut seen);
            read.join(self, one)
        })
    }

    /// Every cell of `site`, joined with what its link's sites hold, or the realm's.
    #[cold]
    fn site_properties(&mut self, site: Site, seen: &mut Vec<Site>) -> Slot {
        if seen.contains(&site) {
            return Slot::UNSET;
        }
        seen.push(site);
        if self.objects.released.contains(site as usize) {
            return Slot::ANY;
        }
        self.watch(Location::Object(site));
        let cells: Vec<Slot> = self.objects.fields(site).collect();
        let own = cells
            .into_iter()
            .fold(undefined(), |read, cell| read.join(self, cell));
        let inherited = match self.objects.links.get(&site).copied() {
            Some(link) if records(self, link) => {
                let links = self.sites(link.value).to_vec();
                links.into_iter().fold(Slot::UNSET, |read, at| {
                    let one = self.site_properties(at, seen);
                    read.join(self, one)
                })
            }
            Some(link) if link.ty == Type::NEVER => Slot::UNSET,
            Some(_) => Slot::ANY,
            None if self.typed_table(site) => Slot::UNSET,
            None => self.realm_properties(site, seen),
        };
        own.join(self, inherited)
    }

    /// What the realm parent of `site` holds: its program-stored cells, and any value for its
    /// own members.
    fn realm_properties(&mut self, site: Site, seen: &mut Vec<Site>) -> Slot {
        let (position, allocation) = self.sites[site as usize];
        let stored = match parent_of(allocation, position) {
            Parent::Realm(holder) => {
                let parent = self.holder_site(holder);
                self.site_properties(parent, seen)
            }
            Parent::End | Parent::Opaque => Slot::UNSET,
        };
        stored.join(self, Slot::ANY)
    }
}

/// Several pool constants can still name the same property.
fn single_atom(atoms: &[Atom]) -> Option<Atom> {
    match atoms {
        [atom] => Some(*atom),
        _ => None,
    }
}

impl AbstractFrame {
    /// Bracket and dot syntax share the same reaching definition when
    /// the key denotes one atom. Only the original row supplies its pc.
    pub(super) fn named_result(
        &mut self,
        stage: &mut Abstract,
        base: Slot,
        atom: Atom,
        destination: Register,
        read: Slot,
    ) -> Slot {
        if stage.before_write(base, atom, self.at.1) {
            self.effect = Some(Effect::Constant(crate::Value::UNDEFINED));
            return undefined();
        }
        self.effect = Some(stage.field_read(base, atom, destination, read));
        read
    }
}

impl<T: AbstractHalf + super::ArenaStage> super::ElementFrame<T> for AbstractFrame {
    fn general_stores(&self) -> bool {
        true
    }
    fn general_loads(&self) -> bool {
        true
    }
    fn element_load(
        &mut self,
        stage: &mut T,
        [base, index]: [Operand; 2],
        destination: Register,
    ) -> Option<(AbstractValue, Type)> {
        let stage = stage.abstract_half();
        let base = self.operand_in(stage, base).unwrap_or(Slot::ANY);
        let key = self.operand_in(stage, index).unwrap_or(Slot::ANY);
        let (read, named) = stage.reading(self.at.1, |s| s.read_key(base, key, &self.stored));
        let read = if let Some(atom) = named {
            self.named_result(stage, base, atom, destination, read)
        } else {
            self.effect = stage.argument_read(base, key, index).or_else(|| Some(Effect::Element {
                base,
                bounded: stage.within_elements(base, key),
                write: None,
            }));
            read
        };
        Some((read.value, read.ty))
    }
    fn element_store(
        &mut self,
        stage: &mut T,
        store: super::KeyedStore,
    ) -> Option<AbstractValue> {
        let stage = stage.abstract_half();
        let (base, key) = (self.slot(store.object), self.slot(store.index));
        let value = self.slot(store.value);
        match stage.writing(self.at.1, |s| s.write_key(base, key, value)) {
            KeyWrite::Named(atom) => {
                self.effect = Some(Effect::Field {
                    base,
                    atom,
                    access: Access::Store(store.value),
                });
                self.remember_field(stage, Some(store.object), atom);
            }
            KeyWrite::Element { bounded } => {
                self.effect = Some(Effect::Element { base, bounded, write: Some(value) });
            }
        }
        Some(AbstractValue::TOP)
    }
}

impl Abstract {
    /// Unknown writes can change the prototype chain. Keep the original
    /// receiver protocol whenever the keys of an implicit prototype escape.
    #[cold]
    pub(in crate::staged) fn private_prototype(&self, slot: Slot, site: Site) -> bool {
        self.prototype_object(slot) && !self.objects.released.contains(site as usize)
            && !self.objects.links.contains_key(&site) && !self.objects.cells.contains_key(&(site, ANY_KEY))
    }

    pub(in crate::staged) fn private_default(&mut self, slot: Slot, site: Site, atom: Atom) -> bool {
        self.private_prototype(slot, site) && self.field_owner(site, atom).is_some()
    }

    /// The allocating body of a unique data property. Array indices can disappear
    /// through length changes, and the legacy prototype setter may redirect a write.
    fn field_owner(&mut self, site: Site, atom: Atom) -> Option<u32> {
        // The implicit prototype is created exactly once with its closure.
        // Releasing the closure exposes this object even without a field store.
        let origin = match self.sites[site as usize].0 {
            Position::Prototype(closure) => {
                self.watch(Location::Object(closure));
                if self.objects.released.contains(closure as usize) || self.prototype_replaced(closure) {
                    return None;
                }
                closure
            }
            Position::Allocation { .. } |
            Position::View { .. } |
            Position::Backing { .. } |
            Position::Construction { .. } |
            Position::Chunk { .. } |
            Position::Intrinsic { .. } |
            Position::Native { .. } |
            Position::Arguments { .. } |
            Position::Installed { .. } |
            Position::Rest { .. } |
            Position::Host { .. } => site,
        };
        let Position::Allocation(owner, pc) = self.sites[origin as usize].0 else {
            return None;
        };
        let unique = if self.typed_table(site) {
            self.direct_edge(owner, pc).is_some()
        } else {
            self.allocated_once(owner, pc)
        };
        (unique
            && !self.objects.released.contains(site as usize)
            && self.data_field(site, atom)).then_some(owner)
    }

    /// Whether a store of the program may have replaced `closure`'s prototype object: a store of
    /// `prototype`, or of a key the solve does not know.
    fn prototype_replaced(&self, closure: Site) -> bool {
        let cells = &self.objects.cells;
        cells.contains_key(&(closure, self.objects.prototype)) || cells.contains_key(&(closure, ANY_KEY))
    }

    /// Whether `stored` proves that `atom` of `site` was stored on every path here, to the one
    /// record `site` makes.
    pub(super) fn proven_field(&mut self, site: Site, atom: Atom, stored: &[Stored]) -> bool {
        stored.contains(&Stored::Field(site, atom)) && self.field_owner(site, atom).is_some()
    }

    /// A field that can occupy one fixed slot without array or prototype
    /// semantics. This is independent of the number of instances at the site.
    pub fn data_field(&self, site: Site, atom: Atom) -> bool {
        use super::Allocation;
        let allocation = self.allocation(site);
        if atom == super::abstract_objects::ELEMENTS {
            return self.single_element(site).is_some();
        }
        let Some(name) = self.objects.names.get(atom.index()) else {
            return false;
        };
        if self.typed_table(site) {
            return true;
        }
        if &**name == "__proto__" {
            return false;
        }
        match allocation {
            Allocation::Empty
            | Allocation::ObjectLiteral { .. }
            | Allocation::ObjectPair { .. } => true,
            Allocation::Array { .. } => atom != self.objects.length && name.parse::<u32>().is_err(),
            Allocation::ArrayOf { .. } |
            Allocation::RegExp { .. } |
            Allocation::ConstArray { .. } |
            Allocation::Closure { .. } |
            Allocation::Template { .. } |
            Allocation::Concat { .. } => false,
        }
    }

    /// Recheck uniqueness and escape at the read. A nil store can remove a
    /// table entry, exposing the inherited value again.
    pub(super) fn initialized_field(
        &mut self,
        receiver: AbstractValue,
        site: Site,
        atom: Atom,
        stored: &[Stored],
    ) -> Option<Slot> {
        let unique = self.proven_field(site, atom, stored);
        let defined = self.initialized_own(site, atom);
        let through_receiver = (defined || self.has_field(receiver, atom))
            && !self.objects.released.contains(site as usize)
            && self.data_field(site, atom);
        if !unique && !through_receiver {
            return None;
        }
        let own = self.own(site, atom);
        (!Type::UNDEFINED.is_subtype(own.ty)).then_some(own)
    }
}

impl AbstractFrame {
    /// A singleton address also establishes the write for all its aliases.
    pub(super) fn remember_field(
        &mut self,
        stage: &mut Abstract,
        object: Option<Register>,
        atom: Atom,
    ) {
        if stage.undecided() {
            return;
        }
        let base = object.map_or(self.this, |r| self.slot(r));
        if base.ty != Type::language(crate::ValueType::Object) {
            return;
        }
        if let &[site] = stage.sites(base.value)
            && let Some(owner) = stage.field_owner(site, atom)
        {
            self.remember(Stored::Field(site, atom));
            if stage.bindings().once.contains(owner as usize) {
                return;
            }
        }
        // Receiver identity survives loss of a provisional site singleton.
        // Keep this proof on the value from its first pass through a join.
        if let Some(register) = object {
            self.mark_copies(stage, register, atom);
        } else {
            stage.mark_field(&mut self.this.value, atom);
        }
    }
}

#[cfg(test)]
mod key_tests {
    use super::*;
    use crate::bytecode::KeyRule;

    #[test]
    fn global_text_positions_survive_holes_aliases_and_numeric_spellings() {
        let texts = [
            None, Some("shared".into()), Some("7".into()), None, Some("new".into()),
            Some("shared".into()), Some("new".into()), None,
        ];
        for rule in [KeyRule::TypedValue, KeyRule::CoerceToString] {
            let mut names = vec!["shared".into()];
            let keys = string_keys(&texts, rule, &mut names);
            assert_eq!(keys.len(), texts.len());
            assert_eq!(keys[1], Some(Atom::from_raw(0)));
            assert_eq!(keys[1], keys[5]);
            assert_eq!(keys[4], keys[6]);
            assert_eq!(keys[2].is_some(), rule == KeyRule::TypedValue);
            for (key, text) in keys.iter().zip(&texts) {
                if let Some(atom) = key {
                    assert_eq!(Some(&names[atom.index()]), text.as_ref());
                } else {
                    assert!(text.is_none() || text.as_deref() == Some("7"));
                }
            }
        }
    }
}
