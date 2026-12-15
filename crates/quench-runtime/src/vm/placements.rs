//! The placements the allocation sites of a unit obey: the columns each unit's solve published, keyed by its program
//! and function, and the activation's region records, which the activation frees on return or unwind.

use crate::Value;
use crate::staged::lifetime::Placed;
use crate::vm::{ProgramId, Vm};

/// A placement as a type: each marker is one `Placement` (its `PLACEMENT` is that enum value, the one fact), and its
/// `place` is the one effect that placement has on an allocated object.
pub trait PlacementOf {
    /// The placement the marker stands for.
    const PLACEMENT: Placement;
    /// Applies this placement to `value`, the object a site just allocated.
    fn place(vm: &mut Vm, value: Value);
}

/// A record on the collector's arena: nothing to do at allocation.
pub struct Collector;

/// A record of the image's static data: pinned as a root.
pub struct Static;

/// A record of the running activation's region: recorded for the activation to free on return.
pub struct Region;

impl PlacementOf for Collector {
    const PLACEMENT: Placement = Placement::Collector;

    #[inline(always)]
    fn place(_vm: &mut Vm, _value: Value) {}
}

impl PlacementOf for Static {
    const PLACEMENT: Placement = Placement::StaticData;

    #[inline(always)]
    fn place(vm: &mut Vm, value: Value) {
        vm.heap.pin_static(value);
    }
}

impl PlacementOf for Region {
    const PLACEMENT: Placement = Placement::ActivationFrame;

    #[inline(always)]
    fn place(vm: &mut Vm, value: Value) {
        vm.record_region(value);
    }
}

impl Vm {
    /// The proof of the allocation at `pc` of `function` in `program`: the published columns' answer, `None` (the
    /// collector's arena) else. A generator or async body is always on the collector (`placeable`).
    pub fn site_placed(&self, program: ProgramId, function: u32, pc: u32) -> Option<&Placed> {
        match self.placements.get(&(program, function)) {
            Some(columns) if self.placeable(program, function) => columns.at(function, pc),
            _ => None,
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

    /// Applies the proof `placed` gives to `value`, the object a site just allocated. `None` and `Placed::Heap` are the
    /// collector's arena, which records nothing. A `Static` object is pinned as a root. A `Region` object is recorded in
    /// the running activation's region. A `Register` object keeps its heap record here: the interpreter keeps no
    /// variables, so it is region-recorded like a region object. The borrowed proof is minted afresh and spent through
    /// the site's typed handle (`Proof::alloc`), so the table that holds it keeps it.
    pub fn place_allocated(&mut self, placed: Option<&Placed>, value: Value) -> Value {
        match placed {
            None | Some(Placed::Heap(_)) => {}
            Some(Placed::Static(proof)) => self.pin_static_allocation(proof.mint().alloc(value).word()),
            Some(Placed::Region(proof)) => self.record_region(proof.mint().alloc(value).word()),
            Some(Placed::Register(proof)) => self.record_region(proof.mint().alloc(value).word()),
        }
        value
    }

    /// Pins `value`, a static site's object, as a root: the action of a `Static` proof (`place_allocated`), also taken
    /// by a lane row whose form the static proof chose.
    pub fn pin_static_allocation(&mut self, value: Value) {
        self.heap.pin_static(value);
    }

    /// The region mark an activation saves on entry: the number of region records held now.
    pub fn enter_region(&self) -> usize {
        self.region_records.len()
    }

    /// Records `value`, an object a `Region` or `Register` allocation made, as a region record of the running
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
