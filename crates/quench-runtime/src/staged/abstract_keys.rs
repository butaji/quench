//! The abstract VM's keyed access: a Number key reads and writes a site's elements (`undefined`
//! and `null` their own atoms). A known nonnumeric string names its own cell. Any other
//! key may name any property, so a store of one joins a cell every read of the site sees
//! (`ANY_KEY`), and a read of one joins every cell along the chain, with any value for what the
//! realm holds there.

use super::abstract_bindings::Stored;
use super::abstract_frame::{AbstractFrame, Access, Effect, Slot};
use super::abstract_objects::{ELEMENTS, Position, records, undefined};
use super::abstract_program::Location;
use super::abstract_realm::{Parent, parent_of};
use super::abstract_stage::{Abstract, AbstractValue, Site};
use crate::bytecode::{Operand, Register};
use crate::typed_ir::Type;

/// The cell key of what stores of keys the solve does not know wrote: every read of the site
/// joins it.
pub const ANY_KEY: u32 = u32::MAX - 1;

/// The keys that name elements: Numbers and BigInts.
fn index() -> Type {
    Type::NUMBER.join(Type::language(crate::ValueType::BigInt))
}

/// Intern literal keys alongside the program atoms so a named and a keyed
/// access to the same property share a cell. Numeric spellings alias an
/// element only under string coercion.
#[cold]
pub(super) fn string_keys(
    program: &crate::ResidualProgram,
    names: &mut Vec<std::rc::Rc<str>>,
) -> Vec<Option<u32>> {
    use std::collections::HashMap;
    let mut atoms: HashMap<_, _> = names.iter().cloned().zip(0u32..).collect();
    let mut keys = Vec::new();
    for (index, constant) in program.constants.iter().enumerate() {
        let crate::bytecode::Constant::String(text) = constant else {
            continue;
        };
        if program.key_rule == crate::bytecode::KeyRule::CoerceToString && text.parse::<f64>().is_ok() {
            continue;
        }
        let atom = atoms.entry(text.clone()).or_insert_with(|| {
            names.push(text.clone());
            (names.len() - 1) as u32
        });
        keys.resize(index + 1, None);
        keys[index] = Some(*atom);
    }
    keys
}

impl Abstract {
    /// An unknown spelling requires the general access even if the other
    /// alternatives all name known properties.
    #[cold]
    fn string_keys(&self, key: Slot) -> Option<smallvec::SmallVec<[u32; 1]>> {
        if !key.ty.is_subtype(Type::language(crate::ValueType::String)) {
            return None;
        }
        let mut atoms = smallvec::SmallVec::new();
        for &index in self.string_indices(&key.value)? {
            let atom = self
                .objects
                .string_keys
                .get(index as usize)
                .copied()
                .flatten()?;
            if atoms.last() != Some(&atom) {
                atoms.push(atom);
            }
        }
        Some(atoms)
    }

    /// Read the possible named cells, elements, or any property for an unknown key.
    #[cold]
    pub fn keyed_load(&mut self, base: Slot, key: Slot) -> Slot {
        self.read_key(base, key, &[]).0
    }

    #[cold]
    pub(super) fn read_key(
        &mut self,
        base: Slot,
        key: Slot,
        stored: &[Stored],
    ) -> (Slot, Option<u32>) {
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

    /// The atom written on every path, if the key names just one.
    fn write_key(&mut self, base: Slot, key: Slot, value: Slot) -> Option<u32> {
        if let Some(atoms) = self.string_keys(key) {
            for &atom in &atoms {
                self.named_store(base, atom, value);
            }
            return single_atom(&atoms);
        }
        // A store at or past the fewest elements may leave a hole below it; one below them replaces an element.
        if !self.within_elements(base, key) {
            self.holed(base);
        }
        let cell = if key.ty.is_subtype(index()) {
            ELEMENTS
        } else {
            ANY_KEY
        };
        self.named_store(base, cell, value);
        None
    }

    /// Any property of `base`: every cell of its sites and of what they link to, and any value the
    /// realm holds at the chain's end.
    #[cold]
    fn any_property(&mut self, base: Slot) -> Slot {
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
fn single_atom(atoms: &[u32]) -> Option<u32> {
    match atoms {
        [atom] => Some(*atom),
        _ => None,
    }
}

impl super::ElementFrame<Abstract> for AbstractFrame {
    fn general_stores(&self) -> bool {
        true
    }
    fn general_loads(&self) -> bool {
        true
    }
    fn element_load(
        &mut self,
        stage: &mut Abstract,
        [base, index]: [Operand; 2],
        destination: Register,
    ) -> Option<(AbstractValue, Type)> {
        let base = self.operand_in(stage, base).unwrap_or(Slot::ANY);
        let key = self.operand_in(stage, index).unwrap_or(Slot::ANY);
        let (read, named) = stage.read_key(base, key, &self.stored);
        self.effect = match named {
            Some(atom) => Some(stage.field_read(base, atom, destination)),
            None => stage.argument_read(base, key, index).or(Some(Effect::Element {
                base,
                bounded: stage.within_elements(base, key),
                write: None,
            })),
        };
        Some((read.value, read.ty))
    }
    fn element_store(
        &mut self,
        stage: &mut Abstract,
        store: super::KeyedStore,
    ) -> Option<AbstractValue> {
        let (base, key) = (self.slot(store.object), self.slot(store.index));
        let value = self.slot(store.value);
        // Before `write_key` may hole the records: the fact is the records' as the store found them.
        let bounded = stage.within_elements(base, key);
        if let Some(atom) = stage.write_key(base, key, value) {
            self.effect = Some(Effect::Field {
                base,
                atom,
                access: Access::Store(store.value),
            });
            self.remember_field(stage, Some(store.object), atom);
        } else {
            self.effect = Some(Effect::Element {
                base,
                bounded,
                write: Some(value),
            });
        }
        Some(AbstractValue::TOP)
    }
}

impl Abstract {
    /// No instruction before a backward edge's target can execute twice
    /// within an activation. Include handler and table edges in the proof.
    pub(super) fn allocation_prefix(
        &mut self,
        index: u32,
        blocks: &crate::compile::aot_facts::Blocks,
    ) {
        if self.bindings().once != Some(index) {
            return;
        }
        self.bindings_mut().prefix = blocks
            .targets
            .iter()
            .enumerate()
            .flat_map(|(from, targets)| targets.iter().filter(move |&&to| to <= from))
            .map(|&to| blocks.ranges[to].start)
            .min()
            .unwrap_or(usize::MAX);
    }

    pub(super) fn allocated_once(&self, owner: u32, pc: u32) -> bool {
        self.bindings().once == Some(owner) && (pc as usize) < self.bindings().prefix
    }

    /// An ordinary data property of the one record `site` makes. Array indices can disappear
    /// through length changes, and the legacy prototype setter may redirect a write.
    fn single_field(&self, site: Site, atom: u32) -> bool {
        self.unique_record(site).is_some_and(|(owner, pc)| {
            self.allocated_once(owner, pc)
                && !self.objects.released.contains(site as usize)
                && self.data_field(site, atom)
        })
    }

    /// The allocation whose one record `site` is: its own, or the closure allocation whose
    /// prototype object it is (`closure_prototype`). A prototype is unique while no store replaced
    /// it and no code the solve does not see holds its closure.
    fn unique_record(&self, site: Site) -> Option<(u32, u32)> {
        match self.sites[site as usize].0 {
            Position::Allocation(owner, pc) => Some((owner, pc)),
            Position::Prototype(closure) => {
                let Position::Allocation(owner, pc) = self.sites[closure as usize].0 else {
                    return None;
                };
                let kept = !self.prototype_replaced(closure)
                    && !self.objects.released.contains(closure as usize);
                kept.then_some((owner, pc))
            }
            _ => None,
        }
    }

    /// Whether a store of the program may have replaced `closure`'s prototype object: a store of
    /// `prototype`, or of a key the solve does not know.
    fn prototype_replaced(&self, closure: Site) -> bool {
        [self.objects.prototype, ANY_KEY]
            .into_iter()
            .any(|atom| self.objects.cells.contains_key(&(closure, atom)))
    }

    /// Whether `stored` proves that `atom` of `site` was stored on every path here, to the one
    /// record `site` makes: its own cell is present.
    pub(super) fn proven_field(&self, site: Site, atom: u32, stored: &[Stored]) -> bool {
        stored.contains(&Stored::Field(site, atom)) && self.single_field(site, atom)
    }

    /// A field that can occupy one fixed slot without array or prototype
    /// semantics. This is independent of the number of instances at the site.
    pub fn data_field(&self, site: Site, atom: u32) -> bool {
        use super::Allocation;
        let allocation = self.allocation(site);
        let Some(name) = self.objects.names.get(atom as usize) else {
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
            _ => false,
        }
    }

    /// Recheck uniqueness and escape at the read. A nil store can remove a
    /// table entry, exposing the inherited value again.
    pub(super) fn initialized_field(
        &mut self,
        receiver: AbstractValue,
        site: Site,
        atom: u32,
        stored: &[Stored],
    ) -> Option<Slot> {
        let unique = self.proven_field(site, atom, stored);
        let defined = self.objects.definite.contains(&(site, atom));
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
        atom: u32,
    ) {
        if stage.undecided() {
            return;
        }
        let base = object.map_or(self.this, |r| self.slot(r));
        if base.ty != Type::language(crate::ValueType::Object) {
            return;
        }
        if let &[site] = stage.sites(base.value)
            && stage.single_field(site, atom)
        {
            self.remember(Stored::Field(site, atom));
        } else if let Some(register) = object {
            self.mark_copies(stage, register, atom);
        } else {
            stage.mark_field(&mut self.this.value, atom);
        }
    }
}
