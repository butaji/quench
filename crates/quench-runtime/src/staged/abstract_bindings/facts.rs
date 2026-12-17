//! Definite initialization belongs to the control-flow path. Successors
//! share the proof until an edge adds a write or a join loses a guarantee.

use super::Stored;
use std::{ops::Deref, rc::Rc};

/// The empty proof has no allocation. Expose a slice so that mutation cannot
/// bypass copy-on-write or leave a second representation of the empty proof.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StoredFacts(Option<Rc<Vec<Stored>>>);

impl Deref for StoredFacts {
    type Target = [Stored];

    fn deref(&self) -> &[Stored] {
        self.0.as_deref().map_or(&[], Vec::as_slice)
    }
}

impl FromIterator<Stored> for StoredFacts {
    fn from_iter<T: IntoIterator<Item = Stored>>(iter: T) -> Self {
        let cells: Vec<_> = iter.into_iter().collect();
        Self((!cells.is_empty()).then(|| Rc::new(cells)))
    }
}

impl Extend<Stored> for StoredFacts {
    fn extend<T: IntoIterator<Item = Stored>>(&mut self, iter: T) {
        let mut incoming = iter.into_iter();
        let Some(first) = incoming.next() else { return };
        let cells = Rc::make_mut(self.0.get_or_insert_with(Rc::default));
        cells.push(first);
        cells.extend(incoming);
    }
}

impl StoredFacts {
    /// A field must reach both entries, but its range must cover either
    /// input. Use the same widening point as the register carrying it.
    fn merge_cell(&self, cell: Stored, widen: bool) -> Option<Stored> {
        let Stored::ArgumentField(mut field) = cell else {
            return self.contains(&cell).then_some(cell);
        };
        let incoming = self.iter().find_map(|fact| match fact {
            Stored::ArgumentField(other) if other.site == field.site && other.atom == field.atom =>
                Some(other.value),
            _ => None,
        })?;
        // A nullish seed must agree exactly on all incoming edges.
        if field.value != incoming {
            let (old, next) = (field.value.int_range()?, incoming.int_range()?);
            field.value = crate::typed_ir::Type::int(if widen { old.widen(next) } else { old.join(next) });
        }
        Some(Stored::ArgumentField(field))
    }

    /// Shared cells do not carry activation-local argument ranges.
    pub(in crate::staged) fn intersect(&mut self, other: &Self) -> bool {
        self.join(other, false)
    }

    /// A different insertion order is still the same proof. Only detach
    /// when a fact actually changes, and preserve predecessor order.
    pub(in crate::staged) fn join(&mut self, other: &Self, widen: bool) -> bool {
        if std::ptr::eq(&**self, &**other) {
            return false;
        }
        let unchecked = Stored::unchecked_suffix(self, other);
        if unchecked.iter().all(|&cell| other.merge_cell(cell, widen) == Some(cell)) {
            return false;
        }
        if other.is_empty() {
            self.0 = None;
        } else if let Some(owner) = &mut self.0 {
            let cells = Rc::make_mut(owner);
            cells.retain_mut(|cell| {
                let Some(merged) = other.merge_cell(*cell, widen) else { return false };
                *cell = merged;
                true
            });
            if cells.is_empty() {
                self.0 = None;
            }
        }
        true
    }

    /// Call edges carry only identities shared by both activations. Field
    /// reads separately establish ownership, escape and possible deletion.
    pub(in crate::staged) fn shared(&self) -> Self {
        let shared = |cell: &Stored| match cell {
            Stored::Binding(_) | Stored::Field(..) => true,
            Stored::Local(_) | Stored::Captured(_) | Stored::Receiver(..) | Stored::CountedReceiver { .. } | Stored::ArgumentField(_) => false,
        };
        if self.iter().all(shared) {
            return self.clone();
        }
        self.iter().copied().filter(shared).collect()
    }
}
