//! The pending half of a lane body: the lowered method's own handles and the plan it runs from. The plan keeps the lowered method's facts and code generation inputs together.

use super::*;

#[quench_macros::ext(PendingLaneMethodOps1)]
impl PendingLaneMethod {
    /// Makes it stale where its code names shape ids, which a compaction renumbers.
    pub(crate) fn retire_named_shapes(&self) {
        if self.plan.names_shapes() {
            self.watch.retire();
        }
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
            std::task::Poll::Ready(Some(Lowered::Compiled {
                lowered,
                ir,
                code: Ok(code),
            })) => LaneCompile::Lowered(self, lowered, ir, code),
            std::task::Poll::Ready(Some(Lowered::Compiled {
                code: Err(reason), ..
            })) if self.plan.replans(reason) => {
                LaneCompile::Replan(std::mem::take(&mut self.generic), self.plan.budget)
            }
            std::task::Poll::Ready(Some(Lowered::Oversized)) => {
                LaneCompile::Replan(std::mem::take(&mut self.generic), self.plan.budget)
            }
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
        self.unit
            .frames
            .iter()
            .filter_map(|frame| frame.target.identity())
            .chain(self.direct.iter().map(|callee| callee.callee))
            .collect()
    }

    /// Whether a rejection of its code is one planning again with less inlined addresses.
    pub(super) fn replans(&self, reason: super::jit_backend::NativeCompileRejection) -> bool {
        reason.exceeds_code_budget() && !self.unit.frames.is_empty() && self.budget > 0
    }

    /// The facts its code relies on, its direct callees' included.
    pub(super) fn dependencies(&self) -> LaneDependencies {
        LaneDependencies::of(
            self.fields.iter().flatten().flatten().copied(),
            &self.direct,
        )
    }

    /// As `finish`, over code already placed at the address it will run at: a linking lowering's
    /// page and branch relocations are relative to that address (`live::link_lane_at`), so they
    /// cannot be patched for a later copy.
    pub(crate) fn finish_in(
        self,
        memory: CodeMemory,
        scalar: Option<usize>,
        proven: Option<(usize, Box<[quench_runtime::typed_ir::Type]>)>,
    ) -> Option<LaneMethod> {
        self.finish_placed(memory, scalar, proven)
    }

    /// The method its compiled `code` makes, published to executable memory. The method
    /// takes its direct callees whole: the code names them by address.
    pub(crate) fn finish(
        self,
        code: &[u8],
        scalar: Option<usize>,
        proven: Option<(usize, Box<[quench_runtime::typed_ir::Type]>)>,
    ) -> Option<LaneMethod> {
        let memory = super::code_heap::publishing("u-jit-lane", self.function as usize, || {
            CodeMemory::new(code)
        })?;
        self.finish_placed(memory, scalar, proven)
    }

    /// The method `memory`'s code makes (`finish`, `finish_in`).
    fn finish_placed(
        self,
        memory: CodeMemory,
        scalar: Option<usize>,
        proven: Option<(usize, Box<[quench_runtime::typed_ir::Type]>)>,
    ) -> Option<LaneMethod> {
        let mut lowered = self.lowered;
        let facts = LaneMethodFacts {
            unit: self.unit,
            stable: std::mem::take(&mut lowered.region.stable),
            fields: self.fields,
            direct: self.direct,
            closed: self.closed,
            function: self.function,
            invalidation: self.invalidation,
            tiers: self.tiers,
            fault_poll: lowered.region.fault_poll,
            exits: std::mem::take(&mut lowered.region.exits),
            summary: lowered.region.summary.take(),
            clif: lowered.clif,
            proven_calls: false,
        };
        finish_lane_method(memory, scalar, proven, facts)
    }
}
