//! Map and Set builtins: brand checks.

use super::*;

impl Vm {
    /// Fails with `TypeError: <subject> called on incompatible receiver` unless `receiver`
    /// holds the `brand` cell.
    pub fn require_brand(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        brand: Brand,
        subject: &str,
    ) -> Result<(), JsError> {
        let held = match self.core.heap.get(receiver) {
            Some(Cell::WeakMap { .. }) => Brand::WeakMap,
            Some(Cell::WeakSet { .. }) => Brand::WeakSet,
            Some(Cell::Date { .. }) => Brand::Date,
            _ if self.core.heap.is_map(receiver) => Brand::Map,
            _ if self.core.heap.is_set(receiver) => Brand::Set,
            _ => return Err(self.incompatible_receiver(p, subject)),
        };
        if held == brand {
            Ok(())
        } else {
            Err(self.incompatible_receiver(p, subject))
        }
    }

    pub(super) fn incompatible_receiver(&mut self, p: &ResidualProgram, subject: &str) -> JsError {
        self.type_error(p, format!("{subject} called on incompatible receiver"))
    }
}
