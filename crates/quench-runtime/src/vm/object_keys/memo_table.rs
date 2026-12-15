//! The per-shape key memo's tables: a shape's atoms and its string values.

use super::*;

/// One shape's own enumerable string keys, memoized in `ShapeKeyTable`.
pub(in crate::vm) struct ShapeKeys {
    /// The keys as atoms, in OrdinaryOwnPropertyKeys order. Atoms outlive every collection, so
    /// the entry holds until the table is cleared.
    pub(super) atoms: std::rc::Rc<[Atom]>,
    /// The same keys as string values, made on first use. The heap does not keep an atom's
    /// string, so a collection drops them (`ShapeKeyTable::clear_values`).
    pub(super) values: Option<std::rc::Rc<[Value]>>,
}

/// The per-shape key memo, by shape id. It is not bounded: an entry holds for the shape's life,
/// and only compaction or `retire_dependency` clears the table.
#[derive(Default)]
pub(in crate::vm) struct ShapeKeyTable {
    entries: Vec<Option<ShapeKeys>>,
}

impl ShapeKeyTable {
    pub(super) fn get(&self, shape: ShapeId) -> Option<&ShapeKeys> {
        self.entries.get(shape.index())?.as_ref()
    }

    /// Records `atoms` as `shape`'s keys, with no values made yet.
    pub(super) fn insert(&mut self, shape: ShapeId, atoms: std::rc::Rc<[Atom]>) {
        let index = shape.index();
        if self.entries.len() <= index {
            self.entries.resize_with(index + 1, || None);
        }
        self.entries[index] = Some(ShapeKeys {
            atoms,
            values: None,
        });
    }

    /// Records the string values of `shape`'s keys, which `insert` recorded first.
    pub(super) fn set_values(&mut self, shape: ShapeId, values: std::rc::Rc<[Value]>) {
        if let Some(Some(keys)) = self.entries.get_mut(shape.index()) {
            keys.values = Some(values);
        }
    }

    pub(in crate::vm) fn clear(&mut self) {
        self.entries.clear();
    }

    /// Drops every entry's string values, which a collection may free. The atoms stay.
    pub(in crate::vm) fn clear_values(&mut self) {
        for keys in self.entries.iter_mut().flatten() {
            keys.values = None;
        }
    }
}

