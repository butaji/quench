//! A lane body's two halves: planning, which reads the VM (call targets, field proofs, direct
//! callees) and lowers the unit, and code generation, which reads nothing of it. The plan
//! keeps everything the method holds but its code, so code generation may run on the code
//! generator's thread (`jit_backend::OffThread`) while the program runs on.

use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;

pub(crate) use super::lane_method::{LaneMethodFacts, finish_lane_method};
#[path = "lane_compile/image.rs"]
pub(crate) mod image;








/// A lane body compiling in Cranelift: none can exist. A lane body is BaseJIT's stencil body, stitched
/// at its entry (`LaneBodyOutcome::Base`); the type has no value, so no code can hold or poll one.
pub(crate) enum PendingLaneMethod {}

/// What a function's lane body asks of the VM at an entry past its warm-up.
pub(crate) enum LaneBodyWork<'a> {
    /// Plan a body from a predecessor's leaves (`generic`) and start compiling its code, its
    /// inlining budget halved `shrinks` times (`PendingLaneMethod::shrinks`).
    Start {
        generic: &'a [LaneExit],
        shrinks: u8,
        observed: Option<u32>,
        called: bool,
        caller: &'a crate::dispatch_fast::LaneView,
        /// A loop's body: the loop's span and the iterations it has taken, which weigh its
        /// compile (`loop_model::body_taken`) as `observed` entries weigh a function's.
        looped: Option<(u64, u64)>,
        /// The activation's array parameters sampled at entry, with their element type (`loop_tier::sample_array`).
        arrays: &'a [(
            quench_runtime::bytecode::Register,
            quench_runtime::typed_ir::Type,
        )],
    },
    /// Look for the code of the body compiling, for the view that started it (a plan again
    /// after its code was too large starts from it).
    Poll(Box<dyn std::any::Any>, &'a crate::dispatch_fast::LaneView),
}

/// What the VM did for it.
pub(crate) enum LaneBodyOutcome {
    Compiling(Box<dyn std::any::Any>),
    Published(Rc<PublishedLaneMethod>),
    /// A collection ran while its code compiled: its proofs no longer hold, and it warms again.
    Stale,
    /// Its function has not run long enough to pay for the compile, or callees it would call
    /// directly still warm toward their bodies: it counts on.
    Deferred,
    /// Its function's entries have not yet paid for the compile (`pays_compile`).
    Unpaid,
    /// A b-jit body serves its function better than a u-jit body ever would (`tier_model::Pick::Base`):
    /// the entry stitches one (`Vm::base_body_work`), which needs the entry's parameters.
    Base,
    /// Its unit is too short to amortize an entry and no body calls it: declined until a caller's
    /// compile meets a call to it (`LaneView::demand_body`).
    Short,
    Declined,
}

#[cfg(test)]
#[path = "lane_compile/ahead.rs"]
pub(crate) mod ahead;

/// A lane body's work (`body_work_in_lane`), the route `jit_routes` installs.
pub(crate) type BodyWork = fn(
    &mut Vm,
    &ResidualProgram,
    u32,
    &dyn Fn(u32, u32) -> Vec<CallTarget>,
    &dyn Fn(u32, u32) -> Option<u64>,
    &dyn Fn(Value) -> (usize, usize),
    &dyn Fn(&Vm) -> Vec<DirectCandidates>,
    LaneBodyWork<'_>,
    Option<u32>,
) -> LaneBodyOutcome;

#[quench_macros::ext(CompiledLaneCompileVm)]
impl Vm {
    /// The lane helpers of this process, noted for the coverage census.
    fn process_helpers() -> LaneHelpers {
        let helpers = LaneHelper::addresses();
        quench_runtime::jit_coverage::note_native_helpers(helpers);
        LaneHelpers::Process(helpers)
    }

    /// The unit PCs of stores whose sites added their property to some receiver (they hold
    /// an add entry): each lowers as the store a previous body left at does, through the VM's
    /// adding entries (`LaneHelper::FieldAdd`), which a direct own-slot store cannot be.
    fn adding_stores<'a>(&'a self, unit: &'a lane_unit::Unit) -> impl Iterator<Item = usize> + 'a {
        unit.instructions
            .iter()
            .enumerate()
            .filter(|(_, instruction)| {
                instruction.op().field_store().is_some()
                    && self
                        .field_add_indices
                        .get(self.field_cache_index(instruction.cache_site_index()))
                        != quench_runtime::vm::NO_FIELD_ADD_SET
            })
            .map(|(pc, _)| pc)
    }

    /// Does `work` for `function`'s lane body (`LaneBodyWork`), whose direct callees
    /// `direct` gives; publishes a body whose code compiled while its proofs held. An `entry`
    /// (a caller PC) plans the body to start there, as a running loop enters it.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn body_work_in_lane(
        &mut self,
        program: &ResidualProgram,
        function: u32,
        targets: &dyn Fn(u32, u32) -> Vec<CallTarget>,
        trips: &dyn Fn(u32, u32) -> Option<u64>,
        captures: &dyn Fn(Value) -> (usize, usize),
        direct: &dyn Fn(&Self) -> Vec<DirectCandidates>,
        work: LaneBodyWork<'_>,
        entry: Option<u32>,
    ) -> LaneBodyOutcome {
        // Without the JIT's routes (`jit_routes`) the body declines and the interpreter runs.
        match crate::jit_routes::jit() {
            Some(routes) => (routes.body)(
                self, program, function, targets, trips, captures, direct, work, entry,
            ),
            None => LaneBodyOutcome::Declined,
        }
    }

    /// `body_work_in_lane`'s route, which `jit_routes` installs.
    fn compile_body_work(
        &mut self,
        program: &ResidualProgram,
        function: u32,
        targets: &dyn Fn(u32, u32) -> Vec<CallTarget>,
        trips: &dyn Fn(u32, u32) -> Option<u64>,
        captures: &dyn Fn(Value) -> (usize, usize),
        direct: &dyn Fn(&Self) -> Vec<DirectCandidates>,
        work: LaneBodyWork<'_>,
        entry: Option<u32>,
    ) -> LaneBodyOutcome {
        // A refusal noted while the body plans happened in this function (`quench_runtime::fallback`).
        let _focus = quench_runtime::fallback::focus(program, function, entry.unwrap_or(0));
        let (generic, caller) = match work {
            LaneBodyWork::Start {
                generic, caller, ..
            } => (generic.to_vec(), caller),
            LaneBodyWork::Poll(pending, _) => match *crate::compiled::pending_lane(pending) {},
        };
        let _ = (targets, trips, captures, direct);
        // A function with an ahead-of-time body takes it where a first compile would; every other
        // body is BaseJIT's, which the entry stitches (`Vm::base_body_work`).
        if let Some(unit) = super::admission::ahead_unit(function)
            && !caller.optimize_due()
            && let Some(published) =
                self.install_ahead_body(unit, program, function, entry, &generic)
        {
            caller.note_compile_level(
                true,
                super::ahead_images::ahead_quick_ir(self.programs.tiers(), program, function),
            );
            return LaneBodyOutcome::Published(published);
        }
        LaneBodyOutcome::Base
    }

    /// The scalar plan the construction at `pc` of `function` builds its receiver by: that of
    /// the one callee its site named (`dispatch_fast::scalar_construct_plan`).
    fn construct_plan_of(
        &self,
        targets: &dyn Fn(u32, u32) -> Vec<CallTarget>,
        function: u32,
        pc: u32,
    ) -> Option<ScalarConstructPlan> {
        targets(function, pc)
            .first()
            .and_then(|target| target.identity())
            .and_then(|callee| crate::dispatch_fast::scalar_construct_plan(self, callee))
    }
}

#[quench_macros::ext(CompiledLaneCompileVm2)]
impl Vm {
    /// Registers the writes a unit's raw stores may make (`lane_region::store_domains`) with
    /// the slots' observations; whether every slot already admitted them. A body's slot
    /// dependencies hold its slots at the admitted types, so its runs need not admit again.
    fn admit_lane_stores(
        &mut self,
        domains: Vec<(u32, u16, quench_runtime::typed_ir::Type, bool)>,
    ) -> bool {
        domains
            .into_iter()
            .fold(true, |admitted, (shape, slot, domain, raw)| {
                self.admit_slot_writes_as(shape, usize::from(slot), domain, raw) && admitted
            })
    }
}

#[quench_macros::ext(PendingLaneMethodOps1)]
impl PendingLaneMethod {
    /// Makes it stale where its code names shape ids: it has no value.
    pub(crate) fn retire_named_shapes(&self) {
        match *self {}
    }

    /// How many times its plan halved the inlining budget: it has no value.
    pub(crate) fn shrinks(&self) -> u8 {
        match *self {}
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
        let LaneExit::Inlined { frame, pc } = exit else {
            return exit;
        };
        let Some(inlined) = self.inlined.get(frame) else {
            return exit;
        };
        let calls_here = self
            .inlined
            .iter()
            .any(|call| call.parent == Some(frame) && call.call == pc);
        let constructs_here = program
            .function_get(inlined.target.function as usize)
            .and_then(|body| body.instructions().nth(pc as usize))
            .is_some_and(|instruction| {
                quench_runtime::staged::meaning::means(
                    instruction,
                    quench_runtime::staged::meaning::Meaning::Construct,
                )
            });
        if !calls_here && !constructs_here {
            return exit;
        }
        let mut root = inlined;
        while let Some(parent) = root.parent {
            root = &self.inlined[parent];
        }
        LaneExit::At(root.call as usize)
    }
}

#[path = "lane_compile/dependencies.rs"]
pub(crate) mod dependencies;
pub(crate) use dependencies::LaneDependencies;

#[cfg(test)]
#[path = "lane_compile/tests.rs"]
pub(crate) mod tests;
