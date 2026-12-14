//! The closed solve's placements the interpreter's allocations obey: the columns installed at startup, and the
//! activation's region records, which the activation frees on return or unwind.

use crate::Value;
use crate::staged::lifetime::PlacementColumns;
use crate::vm::Vm;

impl Vm {
    /// Installs the closed solve's placement columns, which the interpreter's allocation sites read.
    pub fn install_placements(&mut self, columns: PlacementColumns) {
        self.placements = columns;
    }

    /// The region mark an activation saves on entry: the number of region records held now.
    pub fn enter_region(&self) -> usize {
        self.region_records.len()
    }

    /// Records `value`, an object an `ActivationFrame` allocation made, as a region record of the running
    /// activation. A value that is not a direct object is not recorded: its site stays on the collector.
    pub fn record_region(&mut self, value: Value) {
        if let Some(index) = value.direct_object_index() {
            self.region_records.push(index);
        }
    }

    /// Frees every region record above `mark`, the mark of the activation that ends, straight to the heap's free
    /// list: the sweep's release of a dead object.
    pub fn leave_region(&mut self, mark: usize) {
        while self.region_records.len() > mark {
            if let Some(id) = self.region_records.pop() {
                self.heap.release_object_record(id);
            }
        }
    }
}
