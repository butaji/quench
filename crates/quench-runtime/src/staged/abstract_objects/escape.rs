//! A callback can be invoked at any time after creation. It inherits
//! definite initialization from that point, but never a snapshot of the
//! contents. Its reads still subscribe to the shared store.
use super::super::abstract_bindings::{Binding, Stored, StoredFacts};
use super::*;

/// The fewest allocation sites of one callee whose captures a closure entry merges: one site has nothing to merge.
const MIN_SHARED_CLOSURE_SITES: usize = 2;

impl Abstract {
    /// Only slots of the run-once environments have a stable identity.
    /// An additional creation path can weaken an already released entry.
    #[cold]
    pub(super) fn closure_created(&mut self, function: u32, stored: &[Stored]) {
        if self.bindings().once.is_empty() {
            return;
        }
        let once = &self.bindings().once;
        let facts: Vec<Stored> = stored
            .iter()
            .copied()
            .filter(|fact| match fact {
                Stored::Binding(Binding::Slot { owner, .. }) => once.contains(*owner as usize),
                _ => false,
            })
            .collect();
        let objects = &mut self.objects;
        let index = function as usize;
        if index >= objects.initialized.len() {
            objects.initialized.resize_with(index + 1, || None);
        }
        match &mut objects.initialized[index] {
            Some(known) => {
                let before = known.len();
                known.retain(|fact| facts.contains(fact));
                if known.len() != before && objects.callbacks.contains(index) {
                    objects.entries.push(function);
                }
            }
            cell => *cell = Some(facts),
        }
    }

    /// Re-entry revokes the single-instance proof for every captured slot.
    pub(in crate::staged) fn callback_entry(&self, function: u32, frame: &mut AbstractFrame) {
        if self.bindings().once.is_empty() {
            return;
        }
        let Some(Some(facts)) = self.objects.initialized.get(function as usize) else {
            return;
        };
        frame.stored.extend(facts.iter().copied());
    }

    /// Hands `values` to code the solve does not see (a call it cannot resolve, a row it cannot
    /// run): every site they reach, through cells and links, is released, and each released
    /// closure's function is queued to be entered with any arguments. An unknown word then names
    /// only released records, so reading any value through it stays sound.
    #[cold]
    pub fn release(&mut self, values: impl IntoIterator<Item = Slot>) {
        let work = values
            .into_iter()
            .flat_map(|slot| self.reachable_sites(slot.value).iter().copied())
            .collect();
        self.release_sites(work);
    }

    /// Project reads to their reachable sites before mutating the frame.
    /// A partial read set is not evidence: replace it with all roots, including
    /// the receiver, before publishing any callbacks.
    #[cold]
    pub(in crate::staged) fn release_reads(
        &mut self,
        frame: &AbstractFrame,
        instruction: crate::bytecode::WideInstruction,
    ) {
        // The image of any read set in an empty allocation domain is empty.
        // This is a property of the current solve, independent of guest data.
        if self.sites.is_empty() {
            return;
        }
        let mut roots = Vec::new();
        let complete = crate::bytecode::unfold::visit_reads(instruction, &mut |register| {
            roots.extend_from_slice(self.reachable_sites(frame.slot(register).value));
        });
        if complete {
            self.release_sites(roots);
        } else {
            self.release(frame.slots.iter().copied().chain([frame.this]));
        }
    }

    /// One transitive walk for every source of roots. Only the root projection
    /// depends on the caller's iterator.
    #[cold]
    fn release_sites(&mut self, mut work: Vec<Site>) {
        while let Some(site) = work.pop() {
            if !self.objects.released.insert_growing(site as usize) {
                continue;
            }
            self.changed(Location::Object(site));
            if let Some(view) = self.objects.views.get(&site) {
                work.push(view.backing);
            }
            if let Allocation::Closure { function } = self.sites[site as usize].1 {
                self.objects.callbacks.insert_growing(function as usize);
                self.objects.entries.push(function);
                // Its prototype object is reached through no cell, yet the code holds it too.
                if let Some(&prototype) = self.site_index.get(&Position::Prototype(site)) {
                    work.push(prototype);
                }
            }
            let held = self
                .objects
                .fields(site)
                .chain(self.objects.links.get(&site).copied());
            for slot in held {
                work.extend_from_slice(self.reachable_sites(slot.value));
            }
        }
    }

    /// The functions released closures may be called as since the last ask.
    pub fn take_released(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.objects.entries)
    }
}

impl Abstract {
    /// Each construction captures its own activation. Retain only the
    /// initialization facts common to every instance of this closure site.
    /// The first construction sets the facts; every later shrink re-runs their readers.
    #[cold]
    pub(super) fn capture_slots(&mut self, site: Site, owner: u32, stored: &[Stored]) {
        let captures = stored.iter().filter_map(|fact| match *fact {
            Stored::Local(slot) => Some(Binding::Slot { owner, slot }),
            Stored::Captured(binding) => Some(binding),
            Stored::Binding { .. } | Stored::Field { .. } | Stored::Receiver(..) | Stored::CountedReceiver { .. } | Stored::ArgumentField { .. } => None,
        });
        match self.objects.captures.get_mut(&site) {
            Some(previous) => {
                let before = previous.len();
                previous.retain(|binding| captures.clone().any(|new| new == *binding));
                if before != previous.len() {
                    self.changed(Location::Object(site));
                }
            }
            None => {
                self.objects.captures.insert(site, captures.collect());
                self.changed(Location::Object(site));
            }
        }
    }

    /// Once a polymorphic edge selects a function, only closure sites
    /// for that source can enter it. Keep their common initialization
    /// facts, never a snapshot of the captured values.
    #[cold]
    pub(in crate::staged) fn closure_entry(
        &mut self,
        callee: Slot,
        source: u32,
        frame: &mut AbstractFrame,
    ) {
        let sites = self.sites(callee.value).len();
        if sites < MIN_SHARED_CLOSURE_SITES {
            return;
        }
        let mut common: Option<Vec<Binding>> = None;
        for index in 0..sites {
            let site = self.sites(callee.value)[index];
            if !matches!(self.allocation(site), Allocation::Closure { function } if function == source)
            {
                continue;
            }
            self.watch(Location::Object(site));
            let Some(captured) = self.objects.captures.get(&site) else {
                return;
            };
            match &mut common {
                None => common = Some(captured.clone()),
                Some(known) => known.retain(|binding| captured.contains(binding)),
            }
        }
        if let Some(known) = common {
            frame.stored.extend(known.into_iter().map(Stored::Captured));
        }
    }

    /// Local facts end at the call. Only the callee's own closure can
    /// establish which of its enclosing slots were already initialized: the
    /// facts its creations share (`capture_slots`), seeded at its entry, and
    /// the caller's own slots it stored before this call when the closure
    /// is the one the caller's activation made (`made_in_activation`).
    #[cold]
    pub(in crate::staged) fn call_bindings(
        &mut self,
        caller: u32,
        callee: Slot,
        stored: &StoredFacts,
    ) -> StoredFacts {
        let mut facts = stored.shared();
        if let &[site] = self.sites(callee.value) {
            // Watched before the first creation records its facts, so the call re-runs then.
            self.watch(Location::Object(site));
            if let Some(captured) = self.objects.captures.get(&site) {
                facts.extend(captured.iter().copied().map(Stored::Captured));
            }
            if self.made_in_activation(site, caller) {
                facts.extend(stored.iter().filter_map(|fact| match *fact {
                    Stored::Local(slot) => Some(Stored::Captured(Binding::Slot {
                        owner: caller,
                        slot,
                    })),
                    _ => None,
                }));
            }
        }
        facts
    }

    /// Whether closure `site`, called from an activation of `caller`, is the closure that very
    /// activation made, so the closure's environment is that activation's own environment.
    /// Proof obligation, all four clauses at every call that relies on it:
    /// 1. `site` is a closure allocated by `caller` at some pc (`Position::Allocation(caller, pc)`).
    /// 2. That allocation runs at most once per activation of `caller`: it precedes every backward
    ///    target of `caller`'s body (`allocated_per_activation`, the allocation prefix).
    /// 3. No value of `site` leaves the activation that made it: `realize` leaks every argument and
    ///    receiver a call passes, `returns` leaks each returned value, and `bind`/`grow` leak every
    ///    value written to a binding or a record cell (`Objects::leaked`). Only a register of
    ///    the activation can then hold an instance of `site`, and only the creation writes one.
    /// 4. No code the solve does not see can have moved a value of `site`: no unseen step may have
    ///    run (`escaped`), and `site` is not released (`Objects::released`).
    ///
    /// Under these, a register naming `site` at a call holds this activation's own closure, or
    /// nothing on a path before its creation, so the caller's stores before the call are the
    /// stores its environment holds.
    #[cold]
    fn made_in_activation(&self, site: Site, caller: u32) -> bool {
        let Position::Allocation(owner, pc) = self.sites[site as usize].0 else {
            return false;
        };
        owner == caller
            && matches!(self.allocation(site), Allocation::Closure { .. })
            && self.allocated_per_activation(owner, pc)
            && !self.escaped()
            && !self.objects.released.contains(site as usize)
            && !self.objects.leaked.contains(site as usize)
    }

    /// The sites of `slots` leave the activation that made them (clause 3 of `made_in_activation`).
    /// A site that newly leaves re-runs the readers that relied on it.
    pub(in crate::staged) fn leak(&mut self, slots: impl IntoIterator<Item = Slot>) {
        for slot in slots {
            for index in 0..self.sites(slot.value).len() {
                let site = self.sites(slot.value)[index];
                if self.objects.leaked.insert_growing(site as usize) {
                    self.changed(Location::Object(site));
                }
            }
        }
    }
}
