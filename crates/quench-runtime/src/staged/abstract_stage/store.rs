//! The abstract heap store: one value per (allocation site, alias region, field), joined over
//! every store to it.

use crate::bytecode::Atom;
use super::{Abstract, AbstractValue, AbstractWord, Site};
use crate::staged::region::{Access, Region};

/// The key of one abstract store cell: a site's word in an alias region, at a field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct Cell {
    site: Site,
    region: Region,
    field: Field,
}

/// Which word of a record a cell is: the property a sealed field word holds, else its byte offset
/// from the record's address, or any word of the region where the offset is not known.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Field {
    Property(Atom),
    Offset(i64),
    Any,
}

impl Abstract {
    /// The cells a store or load names: the analysis's, run once per compilation (`#[cold]` off the
    /// per-operation path).
    #[cold]
    fn cells(&self, at: Access, base: AbstractValue, offset: i32) -> Vec<Cell> {
        let field = match (at.property, base.points.delta()) {
            (Some(property), _) => Field::Property(property),
            (None, Some(delta)) => Field::Offset(delta + i64::from(offset)),
            (None, None) => Field::Any,
        };
        self.sets
            .members(base.points.set())
            .iter()
            .map(|&site| Cell {
                site,
                region: at.region,
                field,
            })
            .collect()
    }

    /// The join of every cell `base + offset` may read; every word where a cell is unknown.
    pub(super) fn load(
        &mut self,
        at: Access,
        base: AbstractValue,
        offset: i32,
        width: AbstractWord,
    ) -> AbstractValue {
        let cells = self.cells(at, base, offset);
        if cells.is_empty() || self.escaped() {
            return AbstractValue::plain(width);
        }
        let mut loaded = AbstractValue::BOTTOM;
        for cell in cells {
            let any = Cell {
                field: Field::Any,
                ..cell
            };
            let (one, other) = (
                self.store.get(&cell).copied(),
                self.store.get(&any).copied(),
            );
            if one.is_none() && other.is_none() {
                return AbstractValue::plain(width);
            }
            let held = one
                .into_iter()
                .chain(other)
                .fold(AbstractValue::BOTTOM, |a, b| self.join(a, b));
            loaded = self.join(loaded, held);
        }
        AbstractValue {
            word: loaded.word.meet(width),
            points: loaded.points,
            reals: loaded.reals,
            ints: loaded.ints,
        }
    }

    /// Joins `value` into every cell `base + offset` may write (a weak update: the store is one
    /// for every run of the program).
    #[cold]
    pub(super) fn store(
        &mut self,
        at: Access,
        base: AbstractValue,
        offset: i32,
        value: AbstractValue,
    ) {
        for cell in self.cells(at, base, offset) {
            let old = self
                .store
                .get(&cell)
                .copied()
                .unwrap_or(AbstractValue::BOTTOM);
            let mut new = self.join(old, value);
            if new != old {
                if self.rounds.visit(cell) {
                    new.word = AbstractWord::TOP;
                    new.reals = crate::typed_ir::Reals::ANY;
                }
                self.store.insert(cell, new);
                self.grew = true;
            }
        }
    }

    /// Every value a store joined into an abstract store cell (`lifetime`: what may be held past an activation).
    pub(in crate::staged) fn stored_values(&self) -> impl Iterator<Item = AbstractValue> + '_ {
        self.store.values().copied()
    }

    /// Whether an abstract store cell belongs to `site` (`lifetime`: its fields are words the solve tracks).
    pub(in crate::staged) fn stores_to(&self, site: Site) -> bool {
        self.store.keys().any(|cell| cell.site == site)
    }
}
