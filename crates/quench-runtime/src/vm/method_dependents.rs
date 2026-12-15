//! The method cache entries that rest on a holder shape's values, retired by a write to them. One `MethodOwner` per
//! holder shape and VM is the dependent code of those values (`subscribe_prototype_values`): an entry's fact holds it,
//! and its retire empties the entries that rest on it at the write, so a hit checks no watch.

use super::*;
use super::method_cache::MethodCacheTable;
use crate::code_dependencies::DependentCode;
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

/// The dependent code of one holder shape's values in one VM's method caches.
pub(in crate::vm) struct MethodOwner {
    caches: Weak<RefCell<MethodCacheTable>>,
    megamorphic: Weak<RefCell<Vec<MethodCacheSet>>>,
    /// The sites that recorded an entry on this owner, each once: a retire visits only these.
    sites: RefCell<Vec<usize>>,
    published: Cell<bool>,
    reader_id: Cell<u64>,
}

impl MethodSites {
    /// The live owner of `shape`'s values, subscribed at its first fill and again after a write retired it. `None`
    /// where the reader table is full.
    pub(super) fn owner_of(&self, shape: u32) -> Option<Rc<MethodOwner>> {
        if let Some(owner) = self.owners.borrow().get(&shape).filter(|owner| owner.is_published()) {
            return Some(Rc::clone(owner));
        }
        let owner = Rc::new(MethodOwner::new(self));
        let code: Rc<dyn DependentCode> = owner.clone();
        if !crate::heap::subscribe_prototype_values(shape, &code) {
            return None;
        }
        self.owners.borrow_mut().insert(shape, Rc::clone(&owner));
        Some(owner)
    }
}

impl MethodOwner {
    fn new(sites: &MethodSites) -> Self {
        Self {
            caches: Rc::downgrade(&sites.caches),
            megamorphic: Rc::downgrade(&sites.megamorphic),
            sites: Default::default(),
            published: Cell::new(true),
            reader_id: Cell::new(0),
        }
    }

    /// Records that `site` holds an entry resting on this owner.
    pub(super) fn note_site(&self, site: usize) {
        let mut sites = self.sites.borrow_mut();
        if !sites.contains(&site) {
            sites.push(site);
        }
    }

    /// Empties the entries of `sites` that rest on this owner: the ways of each site and its megamorphic set.
    fn forget(&self, sites: &[usize]) {
        let (Some(caches), Some(megamorphic)) = (self.caches.upgrade(), self.megamorphic.upgrade()) else {
            return;
        };
        let mut caches = caches.borrow_mut();
        let mut megamorphic = megamorphic.borrow_mut();
        for &site in sites {
            if let Some(ways) = caches.recorded_ways_mut(site) {
                forget_resting(ways, self);
            }
            if let Some(set) = caches.megamorphic_index(site).and_then(|index| megamorphic.get_mut(index)) {
                let len = usize::from(set.len);
                forget_resting(&mut set.entries[..len], self);
            }
        }
    }
}

/// Empties the entries of `entries` that rest on `owner`.
fn forget_resting(entries: &mut [MethodCache], owner: &MethodOwner) {
    for entry in entries.iter_mut().filter(|entry| entry.fact.rests_on(owner)) {
        *entry = EMPTY_METHOD_CACHE;
    }
}

impl DependentCode for MethodOwner {
    fn is_published(&self) -> bool {
        self.published.get()
    }
    fn retire(&self) {
        self.published.set(false);
        let sites = std::mem::take(&mut *self.sites.borrow_mut());
        self.forget(&sites);
    }
    fn reader_id(&self) -> &Cell<u64> {
        &self.reader_id
    }
}
