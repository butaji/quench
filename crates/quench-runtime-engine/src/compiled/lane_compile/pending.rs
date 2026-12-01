//! The pending half of a lane body: the lowered method's own handles and the plan it runs from. The plan keeps the lowered method's facts and code generation inputs together.

use super::*;

#[quench_macros::ext(PendingLaneMethodOps1)]
impl PendingLaneMethod {
    /// Makes it stale where its code names shape ids, which a compaction renumbers.
    pub(crate) fn retire_named_shapes(&self) {
        if self.plan.names_shapes() { self.watch.retire(); }
    }

    /// How many times its plan halved the inlining budget for its code to fit, which a
    /// successor plan of the function starts from.
    pub(crate) fn shrinks(&self) -> u8 {
        (lane_unit::MAX_UNIT_INLINED_INSTRUCTIONS / self.plan.budget.max(1)).ilog2() as u8
    }

    /// What its lowering and compile came to, or itself while they run.
    fn poll(mut self: Box<Self>) -> Result<LaneCompile, Box<Self>> {
        Ok(match self.code.poll() {
            std::task::Poll::Pending => return Err(self),
            std::task::Poll::Ready(Some(Lowered::Compiled { lowered, ir, code: Ok(code) })) => LaneCompile::Lowered(self, lowered, ir, code),
            std::task::Poll::Ready(Some(Lowered::Compiled { code: Err(reason), .. })) if self.plan.replans(reason) =>
                LaneCompile::Replan(std::mem::take(&mut self.generic), self.plan.budget),
            std::task::Poll::Ready(Some(Lowered::Oversized)) => LaneCompile::Replan(std::mem::take(&mut self.generic), self.plan.budget),
            std::task::Poll::Ready(_) => LaneCompile::Done(None),
        })
    }
}

impl LanePlan {
    /// Whether its code names shape ids: its field sites', or its direct callees' bodies'.
    fn names_shapes(&self) -> bool {
        !self.fields.is_empty() || !self.direct.is_empty()
    }

    /// The callees its code names by identity: inlined frames' and direct calls'.
    pub(super) fn callees(&self) -> Box<[Value]> {
        self.unit.frames.iter().filter_map(|frame| frame.target.identity())
            .chain(self.direct.iter().map(|callee| callee.callee)).collect()
    }

    /// Whether a rejection of its code is one planning again with less inlined addresses.
    fn replans(&self, reason: super::jit_backend::NativeCompileRejection) -> bool {
        reason.exceeds_code_budget() && !self.unit.frames.is_empty() && self.budget > 0
    }

    /// The facts its code relies on, its direct callees' included.
    pub(super) fn dependencies(&self) -> LaneDependencies {
        LaneDependencies::of(self.fields.iter().flatten().flatten().copied(), &self.direct)
    }

    /// As `finish`, over code already placed at the address it will run at: a linking lowering's
    /// page and branch relocations are relative to that address (`live::link_lane_at`), so they
    /// cannot be patched for a later copy.
    pub(crate) fn finish_in(self, memory: CodeMemory, scalar: Option<usize>, proven: Option<(usize, Box<[quench_runtime::typed_ir::Type]>)>) -> Option<LaneMethod> {
        self.finish_placed(memory, scalar, proven)
    }

    /// The method its compiled `code` makes, published to executable memory. The method
    /// takes its direct callees whole: the code names them by address.
    pub(crate) fn finish(self, code: &[u8], scalar: Option<usize>, proven: Option<(usize, Box<[quench_runtime::typed_ir::Type]>)>) -> Option<LaneMethod> {
        let memory = super::code_heap::publishing("u-jit-lane", self.function as usize, || CodeMemory::new(code))?;
        self.finish_placed(memory, scalar, proven)
    }

    /// The method `memory`'s code makes (`finish`, `finish_in`).
    fn finish_placed(self, memory: CodeMemory, scalar: Option<usize>, proven: Option<(usize, Box<[quench_runtime::typed_ir::Type]>)>) -> Option<LaneMethod> {
        let mut lowered = self.lowered;
        let facts = LaneMethodFacts {
            unit: self.unit, stable: std::mem::take(&mut lowered.region.stable), fields: self.fields,
            direct: self.direct, closed: self.closed, function: self.function, invalidation: self.invalidation,
            tiers: self.tiers, fault_poll: lowered.region.fault_poll,
            exits: std::mem::take(&mut lowered.region.exits), summary: lowered.region.summary.take(), clif: lowered.clif, proven_calls: false,
        };
        finish_lane_method(memory, scalar, proven, facts)
    }
}

#[quench_macros::ext(LaneMethodOps4)]
impl LaneMethod {
    /// A leave as the next body's feedback (`LaneLeaves`): one at an inlined call whose
    /// callee was none of the alternatives it inlined is the leave of the caller's call that
    /// inlined its frame, which the next body then makes itself (`Vm::bindings_in_lane`), so its
    /// callees run in their own bodies instead of the whole caller's remainder in the lane.
    /// A leave at a construction inside an inlined frame is the same: a construction no plan
    /// makes is generic only at a caller record (`Lowering::construct`), so the callee that
    /// holds it keeps its own body.
    #[inline]
    pub(crate) fn feedback(&self, exit: LaneExit, program: &ResidualProgram) -> LaneExit {
        let LaneExit::Inlined { frame, pc } = exit else { return exit };
        let Some(inlined) = self.inlined.get(frame) else { return exit };
        let calls_here = self.inlined.iter().any(|call| call.parent == Some(frame) && call.call == pc);
        let constructs_here = program.function_get(inlined.target.function as usize)
            .and_then(|body| body.instructions().nth(pc as usize))
            .is_some_and(|instruction| quench_runtime::staged::meaning::means(instruction, quench_runtime::staged::meaning::Meaning::Construct));
        if !calls_here && !constructs_here {
            return exit;
        }
        let mut root = inlined;
        while let Some(parent) = root.parent { root = &self.inlined[parent]; }
        LaneExit::At(root.call as usize)
    }
}
