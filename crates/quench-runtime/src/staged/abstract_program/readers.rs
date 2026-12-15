//! Dependencies of closed program summaries on shared abstract storage.
use crate::bytecode::Atom;
use super::{Abstract, BitSet, Solved};
use crate::staged::abstract_stage::Site;
use std::collections::HashMap;

/// A named read observes one field and the structure of its site. Whole
/// object readers also observe growth of every individual field.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(in crate::staged) enum Location {
    ViewPrototype,
    ArrayIteration,
    Activation(u32),
    Object(Site),
    Structure(Site),
    Field(Site, Atom),
    Binding(crate::staged::abstract_bindings::Binding),
}

/// Each read subscribes the current solve, even when the cell is still
/// empty. Growth consumes the subscription. The next solve renews it
/// only if the read remains reachable.
#[derive(Default)]
pub(in crate::staged) struct Readers {
    pub(super) current: Option<usize>,
    by_location: HashMap<Location, BitSet>,
    pub(super) pending: BitSet,
}

impl Abstract {
    pub(in crate::staged) fn watch(&mut self, location: Location) {
        if let Some(index) = self.readers.current {
            self.readers
                .by_location
                .entry(location)
                .or_default()
                .insert_growing(index);
        }
    }

    pub(in crate::staged) fn watch_field(&mut self, site: Site, atom: Atom) {
        self.watch(Location::Structure(site));
        self.watch(Location::Field(site, atom));
    }

    /// Unknown writes alias every named read. Escape and link changes
    /// take the same broad path, without scanning the site's field keys.
    pub(in crate::staged) fn changed(&mut self, location: Location) {
        if let Location::Object(site) = location {
            self.wake(Location::Structure(site));
        }
        self.wake(location);
    }

    pub(in crate::staged) fn changed_field(&mut self, site: Site, atom: Atom) {
        if atom == crate::staged::abstract_keys::ANY_KEY {
            self.changed(Location::Object(site));
        } else {
            self.wake(Location::Field(site, atom));
            self.wake(Location::Object(site));
        }
    }

    fn wake(&mut self, location: Location) {
        if self.readers.current.is_none() {
            self.mark_grown();
        } else if let Some(readers) = self.readers.by_location.remove(&location) {
            self.readers.pending.union_with(&readers);
        }
    }

    /// Escape, re-entry and raw heap writes still invalidate all summaries.
    pub(super) fn schedule(&mut self, dirty: &mut BitSet, solved: &[Option<Solved>]) {
        dirty.union_with(&self.readers.pending);
        self.readers.pending.clear();
        if self.grew() {
            for (index, done) in solved.iter().enumerate() {
                if done.is_some() {
                    dirty.insert(index);
                }
            }
        }
    }
}
