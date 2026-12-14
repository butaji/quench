//! A callback can be invoked at any time after creation. It inherits
//! definite initialization from that point, but never a snapshot of the
//! contents. Its reads still subscribe to the shared store.
use super::super::abstract_bindings::{Binding, Stored};
use super::*;

impl Abstract {
    /// Only slots of the single-entry environment have a stable identity.
    /// An additional creation path can weaken an already released entry.
    #[cold]
    pub(super) fn closure_created(&mut self, function: u32, stored: &[Stored]) {
        let Some(entry) = self.bindings().once else {
            return;
        };
        let mut slots = crate::bitset::BitSet::default();
        for fact in stored {
            if let Stored::Binding(Binding::Slot { owner, slot }) = *fact
                && owner == entry
            {
                slots.insert_growing(usize::from(slot));
            }
        }
        let objects = &mut self.objects;
        let index = function as usize;
        if index >= objects.initialized.len() {
            objects.initialized.resize_with(index + 1, || None);
        }
        match &mut objects.initialized[index] {
            Some(known) => {
                if known.intersect_with(&slots) && objects.callbacks.contains(index) {
                    objects.entries.push(function);
                }
            }
            cell => *cell = Some(slots),
        }
    }

    /// Re-entry revokes the single-instance proof for every captured slot.
    pub(in crate::staged) fn callback_entry(&self, function: u32, frame: &mut AbstractFrame) {
        let Some(owner) = self.bindings().once else {
            return;
        };
        let Some(Some(slots)) = self.objects.initialized.get(function as usize) else {
            return;
        };
        frame.stored.extend(slots.iter().map(|index| {
            Stored::Binding(Binding::Slot {
                owner,
                slot: index as u16,
            })
        }));
    }

    /// Hands `values` to code the solve does not see (a call it cannot resolve, a row it cannot
    /// run): every site they reach, through cells and links, is released, and each released
    /// closure's function is queued to be entered with any arguments. An unknown word then names
    /// only released records, so reading any value through it stays sound.
    #[cold]
    pub fn release(&mut self, values: impl IntoIterator<Item = Slot>) {
        let mut work: Vec<Site> = values
            .into_iter()
            .flat_map(|slot| self.reachable_sites(slot.value).iter().copied())
            .collect();
        while let Some(site) = work.pop() {
            if !self.objects.released.insert_growing(site as usize) {
                continue;
            }
            self.changed(Location::Object(site));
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
            _ => None,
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

    /// Local facts end at the call. Only the callee's own closure can
    /// establish which of its enclosing slots were already initialized: the
    /// facts its creations share (`capture_slots`), seeded at its entry.
    #[cold]
    pub(in crate::staged) fn call_bindings(
        &mut self,
        callee: Slot,
        stored: &[Stored],
    ) -> Vec<Stored> {
        let mut facts: Vec<_> = Stored::shared(stored).collect();
        if let &[site] = self.sites(callee.value) {
            // Watched before the first creation records its facts, so the call re-runs then.
            self.watch(Location::Object(site));
            if let Some(captured) = self.objects.captures.get(&site) {
                facts.extend(captured.iter().copied().map(Stored::Captured));
            }
        }
        facts
    }
}
