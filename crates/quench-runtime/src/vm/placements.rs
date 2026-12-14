//! The closed solve's placements the interpreter's allocations obey: the columns installed for the entry file, bound to
//! the program the loader compiles from it, and the activation's region records, which the activation frees on return
//! or unwind.

use crate::Value;
use crate::staged::lifetime::{Placement, PlacementColumns};
use crate::vm::{ProgramId, Vm};

impl Vm {
    /// Installs the solve's placement columns of the entry file `name` (its canonical path). They bind to the program
    /// the loader compiles from that file (`bind_placements`), and to no other.
    pub fn install_placements(&mut self, name: String, columns: PlacementColumns) {
        self.pending_placements = Some((name, columns));
        self.placements = None;
    }

    /// Binds the pending columns to `program` when `source_name` is their entry file: the first program the loader
    /// compiles from it, in `evaluate_embedding_prepared_script`. Nothing else binds them.
    pub(crate) fn bind_placements(&mut self, program: ProgramId, source_name: &str) {
        let matches = self
            .pending_placements
            .as_ref()
            .is_some_and(|(name, _)| name == source_name);
        if !matches {
            return;
        }
        if let Some((_, columns)) = self.pending_placements.take() {
            self.placements = Some((program, columns));
        }
    }

    /// The placement of the allocation at `pc` of `function` in `program`: the bound columns' answer where `program` is
    /// the bound program, else `Placement::Collector`.
    pub(crate) fn site_placement(&self, program: ProgramId, function: u32, pc: u32) -> Placement {
        match &self.placements {
            Some((bound, columns)) if *bound == program => columns.at(function, pc),
            _ => Placement::Collector,
        }
    }

    /// Applies `placement` to `value`, the object a site just allocated: a static object is pinned as a root, an
    /// activation's is recorded in the running activation's region, and a collector object is left as it is.
    pub(crate) fn place_allocated(&mut self, placement: Placement, value: Value) -> Value {
        match placement {
            Placement::Collector => {}
            Placement::StaticData => self.heap.pin_static(value),
            Placement::ActivationFrame => self.record_region(value),
        }
        value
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
