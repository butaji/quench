//! The import bindings of the entry body (`ModuleSeed`, `seed_slot`): each reads its exporter's cell, which the solve
//! does not bind, so every access the solve makes of one is recorded here. The projection refuses a file whose solve
//! reads or stores one (`import_access`) until the exporter's cell is lowered.

use super::Binding;
use crate::staged::abstract_stage::Abstract;

/// An access the solve made of an import binding. An import is never stored (ES modules make it a TypeError at run
/// time), so a store outranks a read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ImportAccess {
    Read,
    Stored,
}

impl Abstract {
    /// Whether `binding` is an import the entry body is seeded with.
    pub(super) fn imported(&self, binding: Binding) -> bool {
        self.bindings().imports.contains(&binding)
    }

    /// Records an access to `binding` where it is an import, and returns whether it is one. An import has no cell of
    /// the importing file's own, so its accesses are reported by `import_access`, not as an effect.
    pub(super) fn import_used(&mut self, binding: Binding, write: bool) -> bool {
        if !self.imported(binding) {
            return false;
        }
        let access = if write { ImportAccess::Stored } else { ImportAccess::Read };
        let bindings = self.bindings_mut();
        bindings.import_access = bindings.import_access.max(Some(access));
        true
    }

    /// The strongest access the solve made of an import binding, if it made one. Every access is seen, whatever
    /// effect the row it is in records.
    pub fn import_access(&self) -> Option<ImportAccess> {
        self.bindings().import_access
    }
}
