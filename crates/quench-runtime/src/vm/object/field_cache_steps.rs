//! The shape-set lattice of a field cache site (law 2). A site's get entries rise Empty < Mono < Poly < Mega, Mega being
//! its overflow table (`FieldCacheSet::overflow`); its add entries rise the same rungs, Mega being a full set of ways
//! (`FIELD_ADD_CACHE_WAYS`). A write that rises a rung is a step: it retires the code that read the site, once, through
//! the one registry (`retire_field_cache`). A shape within a rung, and any shape past Mega, is no step and retires nothing,
//! so a site retires at most three times, the lattice height.

use super::*;
use crate::code_dependencies::retire_field_cache;
use quench_rows::Lattice;
use quench_rows::lattice::rise;

/// A rung of a site's shape set, in the order the set grows.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(test, derive(Debug))]
pub(in crate::vm) enum Rung {
    Empty,
    Mono,
    Poly,
    Mega,
}

/// The rungs form a chain: `join` is the higher rung, `meet` the lower.
impl Lattice for Rung {
    const TOP: Self = Rung::Mega;
    const BOTTOM: Self = Rung::Empty;

    fn join(self, other: Self) -> Self {
        self.max(other)
    }

    fn meet(self, other: Self) -> Self {
        self.min(other)
    }
}

impl Vm {
    /// The rung of field cache site `site`'s get entries: the primary entry alone is Mono, a shape table is Poly, and its
    /// overflow is Mega.
    pub(in crate::vm) fn field_get_rung(&self, site: usize) -> Rung {
        let table = self.field.megamorphic_indices.get(site);
        if table != NO_MEGAMORPHIC_FIELD {
            return match self.field.megamorphic[table as usize].overflow {
                Some(_) => Rung::Mega,
                None => Rung::Poly,
            };
        }
        if self.field.caches.get(site).receiver == NO_FIELD_RECEIVER {
            Rung::Empty
        } else {
            Rung::Mono
        }
    }

    /// The rung of field cache site `site`'s add entries, by the ways its set holds.
    pub(in crate::vm) fn field_add_rung(&self, site: usize) -> Rung {
        let index = self.field.add_indices.get(site);
        if index == NO_FIELD_ADD_SET {
            return Rung::Empty;
        }
        match usize::from(self.field.tables.borrow().add_sets[index as usize].len) {
            0 => Rung::Empty,
            1 => Rung::Mono,
            len if len == FIELD_ADD_CACHE_WAYS => Rung::Mega,
            _ => Rung::Poly,
        }
    }
}

/// Retires the code that read field cache site `site` when a write rose it from `before` to `after` (a step).
pub(in crate::vm) fn retire_field_step(site: usize, before: Rung, after: Rung) {
    let mut held = before;
    if rise(&mut held, after, |_, _| true).moved() {
        retire_field_cache(site as u32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rungs_are_a_chain_lattice() {
        quench_rows::lattice::assert_laws(&[Rung::Empty, Rung::Mono, Rung::Poly, Rung::Mega]);
    }
}
