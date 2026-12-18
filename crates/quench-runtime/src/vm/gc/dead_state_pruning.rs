//! Garbage collection: dead state pruning.

use super::*;

impl Vm {
    #[cold]
    #[inline(never)]
    /// Drops dynamic programs that no live function, environment, generator
    /// or activation can run any more, with their constants and caches. Runs
    /// after a full collection, when only live cells remain in the heap.
    pub(super) fn reclaim_unreferenced_programs(&mut self) {
        let mut referenced = crate::bitset::BitSet::new(self.programs.len());
        let mut reference = |program: ProgramId| {
            referenced.checked_insert(program.raw() as usize);
        };
        reference(ProgramId::MAIN);
        reference(self.active.program);
        self.job
            .queue_programs
            .iter()
            .copied()
            .for_each(&mut reference);
        self.eval
            .direct_var_program
            .into_iter()
            .for_each(&mut reference);
        self.frames
            .iter()
            .for_each(|frame| reference(frame.program));
        self.heap.for_each_program_reference(&mut reference);
        self.programs.mark_compiled_code_references(&mut referenced);
        let reclaimed = self.programs.reclaim_unreferenced(referenced);
        if reclaimed.is_empty() {
            return;
        }
        self.drop_reclaimed_programs(reclaimed);
    }

    /// Drops what names the reclaimed programs: their lane records, cache layouts and contexts,
    /// their placements, function values, module functions and template objects.
    fn drop_reclaimed_programs(&mut self, reclaimed: Vec<ProgramId>) {
        // The reclaimed programs' lane records are freed, and a later view may take their
        // addresses, which name the private-name sites' entries.
        self.private.site_homes.clear();
        self.free_cache_layouts_of(reclaimed.iter().copied());
        for program in &reclaimed {
            if let Some(context) = self.program.contexts.get_mut(program.raw() as usize) {
                *context = None;
            }
        }
        self.module.functions.drop_programs(&reclaimed);
        let reclaimed = reclaimed.into_iter().collect::<FxHashSet<_>>();
        self.placements
            .retain(|(program, _), _| !reclaimed.contains(program));
        self.unpublished_placements
            .get_mut()
            .retain(|(program, _, _)| !reclaimed.contains(program));
        self.call
            .function_values
            .retain(|(program, _), _| !reclaimed.contains(program));
        self.realm
            .template_objects
            .retain(|(program, _, _), _| !reclaimed.contains(program));
    }

    /// Drops the unlowered copies of the functions lowered since the last full collection
    /// that no frame runs (`ResidualProgram::release_lowered_tier0`); one a frame runs waits
    /// for the next. Frames match by residual: programs share one.
    pub(super) fn release_lowered_tier0(&mut self) {
        let mut lowered = std::mem::take(self.program.lowered_tier0.get_mut());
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
            .filter_map(|frame| Some((key(self.programs.residual(frame.program)?), frame.function)))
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
        *self.program.lowered_tier0.get_mut() = lowered;
    }

    /// Retires the parked and spare lane stacks after a collection, as `retire_lane_caches`
    /// retires the running one: each forgets the callees the sweep freed and leaves the
    /// generation its targets and memos were resolved under (`LaneStack::advance_generation`),
    /// so once it runs again no entry of a swept closure admits a new closure that took its
    /// heap index: that entry's environment and captures are the dead closure's. A prototype
    /// hint needs no sweep here: a dead prototype's record id is withheld (or its epoch
    /// advances) before any object may take the id (`retire_dead_prototypes`).
    pub(super) fn retire_parked_lanes(&mut self) {
        let heap = &self.heap;
        let stacks = self
            .lane
            .roots
            .iter_mut()
            .map(|parked| &mut *parked.stack)
            .chain(self.lane.spare_stacks.iter_mut().map(|spare| &mut **spare));
        for stack in stacks {
            stack.forget_dead_callees(|value| heap.is_live(value));
            stack.advance_generation();
        }
    }

    /// Drop entries whose promise or callback was swept.
    pub(super) fn prune_dead_promise_tables(&mut self) {
        self.realm
            .promise
            .finally_handler_callbacks
            .retain(|function, _| self.heap.is_live(*function));
        self.realm
            .promise
            .finally_continuation_callbacks
            .retain(|function, _| self.heap.is_live(*function));
        self.realm
            .promise
            .aggregates
            .retain(|aggregate, _| self.heap.is_live(*aggregate));
        self.realm
            .promise
            .aggregate_jobs
            .retain(|job, _| self.heap.is_live(*job));
        self.realm
            .promise
            .reaction_capabilities
            .retain(|promise, _| self.heap.is_live(*promise));
    }
}
