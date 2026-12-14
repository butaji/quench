//! The stores to import bindings. An import binds its exporter's cell (`Scopes::slot`), so a store the program makes to
//! one lands in that cell. An import is never stored (ES modules make it a TypeError at run time), so the solve records
//! such a store here, and the projection refuses the file (`import_stored`).

use crate::staged::abstract_stage::Abstract;

impl Abstract {
    /// Records a store to environment `slot` of function `owner`, where that slot is an import binding.
    pub(super) fn import_store(&mut self, owner: u32, slot: u16) {
        if self.bindings().scopes.import(owner, slot) {
            self.bindings_mut().import_stored = true;
        }
    }

    /// Whether the solve stored to an import binding.
    pub fn import_stored(&self) -> bool {
        self.bindings().import_stored
    }
}
