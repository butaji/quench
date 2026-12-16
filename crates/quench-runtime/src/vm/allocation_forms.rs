//! The row forms of an object allocation site, one per placement. A lane view derives each allocating record in the
//! form its site's placement names, read once there, and keeps the proof each record places by (`LaneView::placements`);
//! execution reads that table, never the `Vm`'s placements. When a function's
//! placements are (re)published, `Vm::retire_placements` re-forms its derived view's records from the forms the view
//! already holds, so no form is built at retirement.

use crate::staged::lifetime::{Placed, PlacementColumns};
use crate::vm::engine_types::{LaneRow, LaneView};
use crate::vm::rewrite::{self, Quicken, UNCONDITIONAL};
use crate::vm::{ProgramId, Vm};
use quench_rows::{Dep, Global};

/// The two rows available to an allocation site, before and after placement.
pub struct AllocationForms {
    pub collector: LaneRow,
    pub placed: LaneRow,
}

impl AllocationForms {
    /// Select the row and mint its evidence from the same observation.
    /// A collector row has no entry in the view's placement table.
    #[inline]
    pub fn select(&self, pc: u32, proof: Option<&Placed>) -> (LaneRow, Option<(u32, Placed)>) {
        match proof {
            None | Some(Placed::Heap(_)) => (self.collector, None),
            Some(proof @ (Placed::Region(_) | Placed::Register(_) | Placed::Static(_))) => {
                (self.placed, Some((pc, proof.mint())))
            }
        }
    }
}

/// The dependency the placement forms rest on: a publication of a function's placements retires it.
pub(in crate::vm) const PLACEMENTS: Dep = Dep::global(Global::Placements);

impl LaneView {
    /// Re-forms each allocating record of this view under the placement `placed` names for its pc, and re-mints the
    /// table of proofs the records place by. A record whose row is none of its forms (fused, or rewritten by another
    /// rule) keeps its row.
    pub(in crate::vm) fn reform_allocations<'p>(&self, placed: &dyn Fn(u32) -> Option<&'p Placed>) {
        let table: Box<[(u32, Placed)]> = self.allocations.iter().filter_map(|(pc, forms)| {
            let (row, entry) = forms.select(*pc, placed(*pc));
            let current = self.records.kind(*pc as usize);
            if current == forms.collector.kind() || current == forms.placed.kind() {
                rewrite::region::<Quicken>(&self.records, *pc as usize, row, UNCONDITIONAL);
            }
            entry
        }).collect();
        // SAFETY: a publication runs at a lane exit, where no lane run holds the view's proofs (`placed_at`).
        unsafe { *self.placements.get() = table };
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
    /// Called at a lane exit, where no lane run holds the records. Columns equal to the published ones are no change, so
    /// they retire nothing: a re-derivation (which every retirement causes) would otherwise publish again forever.
    pub fn publish_placements(&mut self) {
        for (program, function, columns) in std::mem::take(self.unpublished_placements.get_mut()) {
            if self.placements.get(&(program, function)) == Some(&columns) {
                continue;
            }
            self.placements.insert((program, function), columns);
            self.retire_placements(program, function);
        }
    }
}
