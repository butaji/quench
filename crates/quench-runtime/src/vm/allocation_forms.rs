//! The row forms of an object allocation site, one per placement. A lane view derives each allocating record in the
//! form its site's placement names, read once there; execution never reads the placements again. When a function's
//! placements are (re)published, `Vm::retire_placements` re-forms its derived view's records from the forms the view
//! already holds, so no form is built at retirement.

use crate::staged::lifetime::Placed;
use crate::vm::engine_types::{LaneRow, LaneView};
use crate::vm::rewrite::{self, Rule};
use crate::vm::{ProgramId, Vm};
use quench_rows::{Dep, Global};

/// The forms an allocating record takes: the collector's, the region's and the static one, in `form_index` order.
pub const ALLOCATION_FORMS: usize = 3;

/// The dependency the placement forms rest on: a publication of a function's placements retires it.
pub(in crate::vm) const PLACEMENTS: Dep = Dep::global(Global::Placements);

/// The index of the form a site's proof names in a record's `ALLOCATION_FORMS`: `None` (no proof) and `Heap` take the
/// collector's form. A `Register` proof takes the activation form: the interpreter keeps the heap object, and only AOT
/// lowering turns it into variables.
pub fn form_index(placed: Option<&Placed>) -> usize {
    match placed {
        None | Some(Placed::Heap(_)) => 0,
        Some(Placed::Region(_) | Placed::Register(_)) => 1,
        Some(Placed::Static(_)) => 2,
    }
}

impl LaneView {
    /// Re-forms each allocating record of this view under the placement `placement` names for its pc. A record whose
    /// row is none of its forms (fused, or rewritten by another rule) keeps its row.
    pub(in crate::vm) fn reform_allocations<'p>(&self, placed: &dyn Fn(u32) -> Option<&'p Placed>) {
        for (pc, forms) in self.allocations.iter() {
            let current = self.records.kind(*pc as usize);
            if forms.iter().any(|form| form.kind() == current) {
                let row: LaneRow = forms[form_index(placed(*pc))];
                rewrite::region(&self.records, *pc as usize, row, Rule::Quicken);
            }
        }
    }
}

impl Vm {
    /// Re-forms the allocation rows of `function` in `program` under the placements now published. The retirement goes
    /// through the one invalidation path (`retire_dependency`), then each derived view takes the form its pc's placement
    /// names.
    pub fn retire_placements(&mut self, program: ProgramId, function: u32) {
        self.retire_dependency(PLACEMENTS);
        let placed = |pc: u32| self.site_placed(program, function, pc);
        self.programs.reform_allocations(program, function, &placed);
    }

    /// Queues the columns a derivation of `function` in `program` solved. Nothing is published until
    /// `publish_placements` drains the queue.
    pub fn queue_placements(&self, program: ProgramId, function: u32, columns: PlacementColumns) {
        self.unpublished_placements.borrow_mut().push((program, function, columns));
    }

    /// Publishes the queued placement columns, the publication event, then re-forms each function's allocation records
    /// under them: a view derived before its publication reads `Collector` at derivation and takes its placement here.
    /// Called at a lane exit, where no lane run holds the records.
    pub fn publish_placements(&mut self) {
        for (program, function, columns) in std::mem::take(self.unpublished_placements.get_mut()) {
            self.placements.insert((program, function), columns);
            self.retire_placements(program, function);
        }
    }
}
