//! The import bindings of the entry body (`ModuleSeed`, `seed_slot`): each reads its exporter's cell, which the solve
//! does not bind, so every access the solve makes of one is recorded here. A read is recorded at the instruction that
//! makes it (`import_read`), so the projection loads the exporter's cell there. A store is refused by the projection
//! (`import_access`): an import is never stored.

use super::Binding;
use crate::staged::abstract_calls::external_function;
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

    /// Records an access to `binding` made at `at` (function, pc) where it is an import, and returns whether it is one.
    /// An import has no cell of the importing file's own, so its accesses are not effects: a read is kept per
    /// instruction (`import_read`), and any access is reported by `import_access`.
    pub(super) fn import_used(&mut self, binding: Binding, at: (u32, u32), write: bool) -> bool {
        let Binding::Slot { slot, .. } = binding else {
            return false;
        };
        if !self.imported(binding) {
            return false;
        }
        let access = if write { ImportAccess::Stored } else { ImportAccess::Read };
        let bindings = self.bindings_mut();
        bindings.import_access = bindings.import_access.max(Some(access));
        if !write {
            bindings.import_reads.insert(at, slot);
        }
        true
    }

    /// The strongest access the solve made of an import binding, if it made one. Every access is seen, whatever
    /// effect the row it is in records.
    pub fn import_access(&self) -> Option<ImportAccess> {
        self.bindings().import_access
    }

    /// The import slot the instruction at `pc` of function `function` reads, if it reads one: the entry body's
    /// environment slot, whose exporter's cell the projection loads.
    pub fn import_read(&self, function: u32, pc: u32) -> Option<u16> {
        self.bindings().import_reads.get(&(function, pc)).copied()
    }

    /// Whether the instruction at `pc` of function `function` reads an import the solve binds to an external function
    /// (`seed_external`): the value is only ever called, so the read loads nothing.
    pub fn imports_external(&self, function: u32, pc: u32) -> bool {
        let Some(slot) = self.import_read(function, pc) else {
            return false;
        };
        let binding = self.bindings().scopes.slot(function, slot);
        self.bindings()
            .cells
            .get(&binding)
            .is_some_and(|value| external_function(self, *value).is_some())
    }
}
