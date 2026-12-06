//! Garbage collection: dead state pruning.

use super::*;

impl Vm {
    #[cold]
    #[inline(never)]
    /// Drops dynamic programs that no live function, environment, generator
    /// or activation can run any more, with their constants and caches. Runs
    /// after a full collection, when only live cells remain in the heap.
    pub(super) fn reclaim_unreferenced_programs(&mut self) {
        let mut referenced = crate::bitset::BitSet::new(self.program_state.programs.len());
        let mut reference = |program: ProgramId| {
            referenced.checked_insert(program.raw() as usize);
        };
        reference(ProgramId::MAIN);
        reference(self.program_state.active_program);
        self.job_queue
            .job_queue_programs
            .iter()
            .copied()
            .for_each(&mut reference);
        self.program_state
            .direct_eval_var_program
            .into_iter()
            .for_each(&mut reference);
        self.call_stack
            .frames
            .iter()
            .for_each(|frame| reference(frame.program));
        self.core.heap.for_each_program_reference(&mut reference);
        let reclaimed = self.program_state.programs.reclaim_unreferenced(referenced);
        if reclaimed.is_empty() {
            return;
        }
        self.drop_reclaimed_programs(reclaimed);
    }

    /// Drops what names the reclaimed programs: their lane records, their cache layouts, their
    /// function values, module functions and template objects.
    fn drop_reclaimed_programs(&mut self, reclaimed: Vec<ProgramId>) {
        // The reclaimed programs' lane records are freed, and a later view may take their
        // addresses, which name the private-name sites' entries.
        self.shape_proofs.private_site_homes.clear();
        self.free_cache_layouts_of(reclaimed.iter().copied());
        self.object_tables
            .module_functions
            .drop_programs(&reclaimed);
        let reclaimed = reclaimed.into_iter().collect::<FxHashSet<_>>();
        self.object_tables
            .function_values
            .retain(|(program, _), _| !reclaimed.contains(program));
        self.core
            .realm
            .template_objects
            .retain(|(program, _, _), _| !reclaimed.contains(program));
    }

    /// Drops the unlowered copies of the functions lowered since the last full collection
    /// that no frame runs (`ResidualProgram::release_lowered_tier0`); one a frame runs waits
    /// for the next. Frames match by residual: programs share one.
    pub(super) fn release_lowered_tier0(&mut self) {
        let mut lowered = std::mem::take(self.lanes.lowered_tier0.get_mut());
        if lowered.is_empty() {
            return;
        }
        let key = |code: &crate::bytecode::ResidualProgram| std::ptr::from_ref(code) as usize;
        let live = self
            .programs
            .decoded_residuals()
            .map(|code| (key(code), code))
            .collect::<rustc_hash::FxHashMap<_, _>>();
        let active = self
            .frames
            .iter()
            .filter_map(|frame| {
                Some((
                    key(self.program_state.programs.residual(frame.program)?),
                    frame.function,
                ))
            })
            .collect::<FxHashSet<_>>();
        lowered.retain(|&(address, function)| {
            // A residual no program holds any more was dropped with its copies.
            let Some(code) = live.get(&address) else {
                return false;
            };
            if active.contains(&(address, function)) {
                return true;
            }
            // SAFETY: a full collection, and no frame of any program sharing the residual runs
            // the function; references into a copy are held only while a frame runs it.
            unsafe { code.release_lowered_tier0(function as usize) };
            false
        });
        *self.lanes.lowered_tier0.get_mut() = lowered;
    }

    /// A home stays reachable through its environment; entries of swept environments go
    /// before their slots can name new cells.
    pub(super) fn prune_dead_private_homes(&mut self) {
        let heap = &self.core.heap;
        self.object_tables
            .private_homes
            .retain(|key, _| heap.is_live(key.environment));
        self.shape_proofs
            .private_site_homes
            .prune_dead(|value| heap.is_live(value));
    }

    /// Forgets the callees a sweep freed in the parked and spare lane stacks, and retires the
    /// watches of prototype hints whose holder died.
    pub(super) fn forget_dead_parked_lanes_and_hints(&mut self) {
        let heap = &self.core.heap;
        self.lanes.lane_roots.iter_mut().for_each(|parked| {
            parked
                .stack
                .forget_dead_callees(|value| heap.is_live(value))
        });
        self.lanes
            .spare_lane_stacks
            .iter_mut()
            .for_each(|spare| spare.forget_dead_callees(|value| heap.is_live(value)));
        self.field_state
            .holder_hints
            .retire_dead(|holder| heap.is_live(holder));
    }

    /// Prunes the promise tables and the dynamic string table, each entry dropped when the cell
    /// it names was swept. Called after the abandoned contexts are released, as the inline
    /// pruning was.
    pub(super) fn prune_dead_promise_and_string_tables(&mut self) {
        self.core
            .realm
            .promise
            .finally_handler_callbacks
            .retain(|function, _| self.core.heap.is_live(*function));
        self.core
            .realm
            .promise
            .finally_continuation_callbacks
            .retain(|function, _| self.core.heap.is_live(*function));
        self.core
            .realm
            .promise
            .aggregates
            .retain(|aggregate, _| self.core.heap.is_live(*aggregate));
        self.core
            .realm
            .promise
            .aggregate_jobs
            .retain(|job, _| self.core.heap.is_live(*job));
        self.core
            .realm
            .promise
            .reaction_capabilities
            .retain(|promise, _| self.core.heap.is_live(*promise));
        #[cfg(feature = "profile-aggregate")]
        self.retain_live_gc_method_snapshots();
        if let Some(strings) = &mut self.atom_state.dynamic_strings {
            strings.retain(|_, value| self.core.heap.is_live(*value));
        }
    }
}
