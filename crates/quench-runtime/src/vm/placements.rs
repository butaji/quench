//! The placements the allocation sites of a unit obey: the columns each unit's solve published, keyed by its program
//! and function, and the activation's region records, which the activation frees on return or unwind.

use crate::Value;
use crate::staged::lifetime::Placement;
use crate::vm::{ProgramId, Vm};

impl Vm {
    /// The placement of the allocation at `pc` of `function` in `program`: the published columns' answer, else
    /// `Placement::Collector`. A generator or async body is always on the collector (`placeable`).
    pub fn site_placement(&self, program: ProgramId, function: u32, pc: u32) -> Placement {
        match self.placements.get(&(program, function)) {
            Some(columns) if self.placeable(program, function) => columns.at(function, pc),
            _ => Placement::Collector,
        }
    }

    /// Whether `function`'s allocations may take a placement: a generator or async body is always on the collector,
    /// since its activation outlives the call that made it.
    fn placeable(&self, program: ProgramId, function: u32) -> bool {
        self.programs
            .residual(program)
            .and_then(|code| code.function_get(function as usize))
            .is_some_and(|code| !(code.is_async || code.is_generator))
    }

    /// Applies `placement` to `value`, the object a site just allocated: a static object is pinned as a root, an
    /// activation's is recorded in the running activation's region, and a collector object is left as it is. A
    /// scalar-replaced (`Placement::Register`) object keeps its heap record here, so it is region-recorded like an
    /// activation's.
    pub fn place_allocated(&mut self, placement: Placement, value: Value) -> Value {
        match placement {
            Placement::Collector => {}
            Placement::StaticData => self.heap.pin_static(value),
            Placement::ActivationFrame | Placement::Register => self.record_region(value),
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
