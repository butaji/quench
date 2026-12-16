//! The held lifetimes the solve proves: a value's lifetime, what a store may hold in its home, and the
//! passable and confined facts a call's arguments carry (`Proofs::lifetime_at`, `Proofs::store_proof`).

use super::*;

impl<'a> Proofs<'a> {
    /// The join of the placements of `sites`: the lifetime a value naming them may hold. A site with no placement is
    /// `Mixed`, which no escape or home accepts.
    pub(super) fn sites_lifetime(&self, sites: &[Site]) -> HeldLifetime {
        sites.iter().fold(HeldLifetime::Unallocated, |held, &site| {
            held.join(self.plans.get(site as usize).map_or(HeldLifetime::Mixed, held_of))
        })
    }

    /// The lifetime of the value register `register` holds before row `pc` of `function`. `Unallocated` where no path
    /// reaches the row, since then the register holds nothing.
    pub fn lifetime_at(&self, function: u32, pc: usize, register: Register) -> HeldLifetime {
        self.slot(function, pc, register).map_or(HeldLifetime::Unallocated, |slot| self.sites_lifetime(self.stage.sites(slot.value)))
    }

    /// The proof that register `register`, before row `pc` of `function`, may be passed to parameter `index` of the
    /// callee the row calls (index 0 is `this`, `k + 1` the positional `k`). A region value passes only where every
    /// callee the row may enter (`callees_at`) confines that parameter (`Confined`).
    /// On refusal return the same lifetime that failed admission, for the caller's diagnostic.
    pub fn passable_at(&self, function: u32, pc: usize, index: usize, register: Register) -> Result<Passable, HeldLifetime> {
        let held = self.lifetime_at(function, pc, register);
        if let Some(passable) = passable(held) {
            return Ok(passable);
        }
        if held != HeldLifetime::Region {
            return Err(held);
        }
        self.callee_confined(function, pc, index).map(Passable::confined).ok_or(held)
    }

    /// The evidence that the call at `pc` of `function` confines its parameter `index`: every callee it may enter does.
    fn callee_confined(&self, function: u32, pc: usize, index: usize) -> Option<Evidence> {
        let callees = self.callees_at(function, pc)?;
        self.plans.confined().evidence(&callees, index)
    }

    /// The lifetime of the value `function` returns, over all its returns (`Solved::returned`).
    pub fn lifetime_returned(&self, function: u32) -> HeldLifetime {
        self.body(function).map_or(HeldLifetime::Unallocated, |solved| {
            self.sites_lifetime(self.stage.sites(solved.returned.value))
        })
    }

    /// The proof that the field store at row `pc` of `function` may hold its value in its object's home: the value's
    /// lifetime against the lifetime of the sites the object names. `None` where the row is not a store, or the rule
    /// refuses it.
    pub fn store_proof(&self, function: u32, pc: usize) -> Option<StoredProof> {
        let Effect::Field { base, access: Access::Store(value), .. } = self.effect(function, pc)? else {
            return None;
        };
        self.store_of(self.lifetime_at(function, pc, value), self.stage.sites(base.value))
    }

    /// The proof that register `value`, before row `pc` of `function`, may be stored into a home naming `sites` (the
    /// rule `store_proof` applies to a field store, for a store the row makes into records of `sites` itself).
    pub fn store_into(&self, function: u32, pc: usize, value: Register, sites: &[Site]) -> Option<StoredProof> {
        self.store_of(self.lifetime_at(function, pc, value), sites)
    }

    /// The one store rule: a value of lifetime `held` into a home naming `sites` (`StoredProof::new`).
    fn store_of(&self, held: HeldLifetime, sites: &[Site]) -> Option<StoredProof> {
        StoredProof::new(held, self.sites_lifetime(sites))
    }

    /// The proof that the element write at row `pc` of `function` (an element store or a literal's definition) may hold
    /// its value in its array's home: the rule `store_into` applies, to the write's value slot against its base's sites.
    /// `None` where the row is no bounded write, or the rule refuses it.
    pub fn element_store_proof(&self, function: u32, pc: usize) -> Option<StoredProof> {
        let Effect::Element { base, bounded: true, write: Some(written) } = self.effect(function, pc)? else {
            return None;
        };
        self.store_of(self.sites_lifetime(self.stage.sites(written.value)), self.stage.sites(base.value))
    }

    /// The field stores a populated record literal at row `pc` makes into its record `site`: each key, the register its
    /// value is in, and the proof that value may be stored into a home naming `site` (`store_into`). A literal that is
    /// not typed keeps no stores; a typed one whose registers the solve does not name refuses (`None`).
    pub fn literal_stores(&self, function: u32, pc: usize, site: Site) -> Option<Vec<(Atom, Register, StoredProof)>> {
        let Some(keys) = self.stage.private_literal(site) else {
            return Some(Vec::new());
        };
        let registers = self.stage.literal_registers(site)?;
        keys.iter()
            .zip(registers)
            .map(|(&key, register)| Some((key, register, self.store_into(function, pc, register, &[site])?)))
            .collect()
    }
}
