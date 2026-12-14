//! The abstract VM's keyed access: a Number key reads and writes a site's elements (`undefined`
//! and `null` their own atoms); any other
//! key may name any property, so a store of one joins a cell every read of the site sees
//! (`ANY_KEY`), and a read of one joins every cell along the chain, with any value for what the
//! realm holds there.

use super::abstract_frame::{AbstractFrame, Slot};
use super::abstract_objects::{ELEMENTS, records, undefined};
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

impl Abstract {
    /// The VM's keyed read of `key` from `base`: an element where the key is a Number, else any
    /// property.
    #[cold]
    pub fn keyed_load(&mut self, base: Slot, key: Slot) -> Slot {
        if !key.ty.is_subtype(index().join(Type::NULLISH)) {
            return self.any_property(base);
        }
        let mut read = match key.ty.is_subtype(Type::NULLISH) {
            true => Slot::UNSET,
            false => self.element_at(base, key),
        };
        if !key.ty.is_subtype(index()) {
            for atom in self.objects.nullish {
                let named = self.named_load(base, atom);
                read = read.join(self, named);
            }
        }
        read
    }

    /// The VM's keyed store of `value` as `key` of `base`: an element where the key is a
    /// Number, else any property.
    #[cold]
    pub fn keyed_store(&mut self, base: Slot, key: Slot, value: Slot) {
        // A store at or past the fewest elements may leave a hole below it; one below them replaces an element.
        if !self.within_elements(base, key) {
            self.holed(base);
        }
        let cell = match key.ty.is_subtype(index()) {
            true => ELEMENTS,
            false => ANY_KEY,
        };
        self.named_store(base, cell, value);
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
        if self.objects.released.contains(&site) {
            return Slot::ANY;
        }
        let cells: Vec<Slot> = (self.objects.cells.iter())
            .filter(|((at, _), _)| *at == site)
            .map(|(_, cell)| *cell)
            .collect();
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
        [base, key]: [Operand; 2],
        _destination: Register,
    ) -> Option<(AbstractValue, Type)> {
        let base = self.operand_in(stage, base).unwrap_or(Slot::ANY);
        let key = self.operand_in(stage, key).unwrap_or(Slot::ANY);
        let read = stage.keyed_load(base, key);
        Some((read.value, read.ty))
    }
    fn element_store(
        &mut self,
        stage: &mut Abstract,
        store: super::KeyedStore,
    ) -> Option<AbstractValue> {
        let (base, key) = (self.slot(store.object), self.slot(store.index));
        stage.keyed_store(base, key, self.slot(store.value));
        Some(AbstractValue::TOP)
    }
}
