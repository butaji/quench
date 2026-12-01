//! The rounds a body's compile plans and polls: each round plans from a predecessor's leaves and polls for its code, and an ahead-of-time body installs in a first round's place.

use super::*;

#[quench_macros::ext(CompiledLaneRoundsVm)]
impl Vm {
    /// Plans a body again each time its code proves too large, until one round's outcome
    /// stands (`plan_round`).
    fn plan_rounds(
        &mut self,
        program: &ResidualProgram,
        function: u32,
        targets: &dyn Fn(u32, u32) -> Vec<CallTarget>,
        trips: &dyn Fn(u32, u32) -> Option<u64>,
        captures: &dyn Fn(Value) -> (usize, usize),
        direct: &dyn Fn(&Self) -> Vec<DirectCandidates>,
        mut pending: (Vec<LaneExit>, usize),
        round: Rounds<'_>,
    ) -> LaneBodyOutcome {
        // A plan again after its code was too large starts at once, from the background
        // thread's result as from the calling thread's; code the thread compiled at once (or
        // the calling thread, without one) publishes at once.
        loop {
            let (generic, budget) = pending;
            // A function with an ahead-of-time body takes it where a first compile would.
            // One the image's body repaid the optimizing compile for (`LaneView::optimize_due`) compiles instead.
            if let Some(outcome) =
                self.install_ahead_outcome(program, function, round.entry, &generic, round.caller)
            {
                return outcome;
            }
            match self.plan_round(
                program, function, targets, trips, captures, direct, &generic, budget, &round,
            ) {
                Ok(outcome) => return outcome,
                Err(replan) => pending = replan,
            }
        }
    }
    /// One plan of a body from `generic` with its inlining `budget`, started and polled for
    /// its code; `Err` is the replan a poll asks for.
    fn plan_round(
        &mut self,
        program: &ResidualProgram,
        function: u32,
        targets: &dyn Fn(u32, u32) -> Vec<CallTarget>,
        trips: &dyn Fn(u32, u32) -> Option<u64>,
        captures: &dyn Fn(Value) -> (usize, usize),
        direct: &dyn Fn(&Self) -> Vec<DirectCandidates>,
        generic: &[LaneExit],
        budget: usize,
        round: &Rounds<'_>,
    ) -> Result<LaneBodyOutcome, (Vec<LaneExit>, usize)> {
        let direct = direct(self);
        let started = match self.start_lane_method(
            program,
            function,
            targets,
            trips,
            captures,
            &direct,
            generic,
            budget,
            round.entry,
            (round.observed, round.looped),
            round.called,
            round.caller.expect("a started body names its view"),
            round.arrays,
        ) {
            Ok(started) => started,
            Err(reason) => return Ok(unstarted_outcome(reason)),
        };
        // The plan's IR and lowering state, tens of megabytes for the largest bodies, are
        // gone; their pages go back instead of staying this thread's.
        quench_alloc::release_empty_pages();
        self.body_poll_in_lane(program, Box::new(started))
    }
    /// The ahead-of-time body `function` runs in place of a first compile, when its image
    /// installs one and its body has not come due to optimize.
    fn install_ahead_outcome(
        &mut self,
        program: &ResidualProgram,
        function: u32,
        entry: Option<u32>,
        generic: &[LaneExit],
        caller: Option<&crate::dispatch_fast::LaneView>,
    ) -> Option<LaneBodyOutcome> {
        let unit = super::admission::ahead_unit(function)?;
        if caller.is_some_and(|view| view.optimize_due()) {
            return None;
        }
        let published = self.install_ahead_body(unit, program, function, entry, generic)?;
        if let Some(view) = caller {
            view.note_compile_level(
                true,
                super::ahead_images::ahead_quick_ir(self.programs.tiers(), program, function),
            );
        }
        Some(LaneBodyOutcome::Published(published))
    }
}

/// The state a body's plans carry from one round to the next (`compile_body_work`).
pub(super) struct Rounds<'a> {
    pub(super) entry: Option<u32>,
    pub(super) observed: Option<u32>,
    pub(super) looped: Option<(u64, u64)>,
    pub(super) called: bool,
    pub(super) caller: Option<&'a crate::dispatch_fast::LaneView>,
    pub(super) arrays: &'a [(
        quench_runtime::bytecode::Register,
        quench_runtime::typed_ir::Type,
    )],
}

/// The outcome of a body that did not start compiling.
fn unstarted_outcome(reason: Unstarted) -> LaneBodyOutcome {
    match reason {
        Unstarted::Installed(published) => LaneBodyOutcome::Published(published),
        Unstarted::Unpaid => LaneBodyOutcome::Unpaid,
        Unstarted::Base => LaneBodyOutcome::Base,
        Unstarted::Short => LaneBodyOutcome::Short,
        Unstarted::Declined => LaneBodyOutcome::Declined,
    }
}
