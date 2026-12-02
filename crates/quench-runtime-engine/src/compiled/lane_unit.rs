//! The unit a lane body specializes: one function with the callees its call sites' inline
//! caches name spliced in, transitively, under one budget (R3, Linear TOD-1232).
//!
//! A call whose record links one script target (`LaneInstruction::call_link`), to a callee
//! whose body the lane-body lowering runs entirely and every call of which is spliced in in
//! turn, is replaced by a call marker and the callee's renamed instructions. Its registers
//! follow the unit's; its `this` is the call's receiver register; its `Return` moves the
//! value to the call's result and jumps past the call. Each PC of the unit names its origin,
//! so a leave inside a callee makes the activations of its frame and the frames around it,
//! outermost first, through the lane's own call path, and continues at the innermost one's
//! record (`Vm::body_inlined_activation_in_lane`).

#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::bytecode::Function;
use quench_runtime::bytecode::{FieldLookup, ImmediateLayout, Register, WideInstruction};
use quench_runtime::staged::{
    CallEntry, CalleeKind, DirectPlan, Identity, Operation, Resolved, plan_entry,
};
use quench_runtime::typed_ir::BindingTime;
use quench_runtime::value::Value;
#[path = "lane_unit/admission.rs"]
pub(crate) mod admission;
use super::admission::{CalleeUse, admit_callee};
pub(crate) use admission::{InlineScope, inlinable};
use admission::{inline_recovery, returns_or_keeps};
#[path = "lane_unit/inlining.rs"]
mod inlining;
#[cfg(test)]
#[path = "lane_unit/static_hints.rs"]
pub(crate) mod static_hints;
#[path = "lane_unit/weights.rs"]
pub(crate) mod weights;
#[cfg(test)]
pub(crate) use static_hints::static_call_targets;

pub(crate) use quench_runtime::vm::engine_types::CalleeBinding;

pub(crate) use quench_runtime::vm::engine_types::CallRecovery;

pub(crate) use quench_runtime::vm::engine_types::CallTarget;

#[quench_macros::ext(CallTargetOps1)]
impl CallTarget {
    /// The forwarding native this site called the target through.
    pub(crate) fn through(self) -> Option<Value> {
        match self.callee {
            CalleeBinding::Forwarded { through, .. } => Some(through),
            _ => None,
        }
    }
}

/// Where a unit PC comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Origin {
    /// The caller's instruction at this PC.
    Caller(u32),
    /// The instruction at `pc` of inlined `frame`.
    Inlined { frame: usize, pc: u32 },
}

pub(crate) use quench_runtime::vm::engine_types::InlinedCall;

#[quench_macros::ext(InlinedCallOps1)]
impl InlinedCall {
    /// The physical parameter homes initialized by the passed arguments.
    pub(crate) fn passed_registers(
        self,
        callee: &Function,
    ) -> impl Iterator<Item = (Register, Register)> + '_ {
        (0..self.arguments.min(callee.params)).filter_map(move |argument| {
            callee
                .parameter_registers
                .map(|base| base + argument)
                .or_else(|| callee.promoted_register(argument))
                .map(|register| (self.base + register, self.window + argument))
        })
    }

    /// The parent's register 0: the caller's, or the enclosing callee's.
    pub(crate) fn parent_base(&self, frames: &[InlinedCall]) -> Register {
        self.parent.map_or(0, |parent| frames[parent].base)
    }
}

#[derive(Clone)]
pub(crate) struct Unit {
    pub(crate) instructions: Vec<WideInstruction>,
    pub(crate) origins: Vec<Origin>,
    pub(crate) frames: Vec<InlinedCall>,
    /// The unit PC of each frame's call marker, where the call's guards and bindings run.
    pub(crate) markers: Vec<usize>,
    pub(crate) caller_registers: u16,
    pub(crate) registers: u16,
    /// The caller PC past its last instruction, where falling off the unit resumes.
    pub(crate) end: u32,
}

impl Unit {
    /// `frame` and the frames around it, outermost first: the activations a leave inside it
    /// makes.
    pub(crate) fn chain(&self, frame: usize) -> Vec<usize> {
        let mut chain = vec![frame];
        while let Some(parent) = self.frames[*chain.last().expect("a chain has a frame")].parent {
            chain.push(parent);
        }
        chain.reverse();
        chain
    }

    /// Maximum simultaneous inlined activations, derived from the parent graph.
    pub(crate) fn recovery_depth(&self) -> usize {
        (0..self.frames.len())
            .map(|index| self.chain(index).len())
            .max()
            .unwrap_or(0)
    }

    /// Project the original functions' recovery liveness onto unit registers. A suspended
    /// frame retains both its call inputs and continuation state, and so do the frames
    /// around it; callee facts include implicit observations such as legacy f.arguments.
    /// The unit's own CFG then refines the projection, so uses the splice introduces (the
    /// result move after a returning operation, for example) stay live. `None` for a unit
    /// wider than one register set, whose lowering projects each frame's own masks per
    /// query instead (`Lowering::is_live`).
    // HAND-WRITTEN [Operation Return]
    // Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
    // Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
    pub(crate) fn register_masks<'a>(
        &self,
        program: &'a quench_runtime::ResidualProgram,
        caller: u32,
    ) -> Option<std::borrow::Cow<'a, quench_runtime::compile::liveness::RegisterMasks>> {
        use quench_runtime::compile::liveness::{
            ROOT_MAP_REGISTERS, RegisterMasks, RegisterSet, register_bit,
        };
        let caller_masks = program
            .register_root_masks(caller)
            .filter(|masks| !masks.is_windowed())?;
        if self.frames.is_empty()
            && self
                .origins
                .iter()
                .enumerate()
                .all(|(pc, origin)| *origin == Origin::Caller(pc as u32))
        {
            return Some(std::borrow::Cow::Borrowed(caller_masks));
        }
        if self.registers > ROOT_MAP_REGISTERS {
            return None;
        }
        let (suspended, callees) = self.frame_masks(program, caller_masks)?;
        let mut masks = self.origin_masks(caller_masks, &suspended, &callees)?;
        masks.push(caller_masks.get(self.end as usize)?);
        let mut transfers: Vec<_> = self
            .instructions
            .iter()
            .map(|instruction| {
                quench_runtime::compile::liveness::transfer(
                    *instruction,
                    program,
                    &program.field_sites,
                    &program.superinstructions,
                )
            })
            .collect();
        // A marker defines its callee's registers: call admission binds every one.
        for (frame, pc) in self.frames.iter().zip(&self.markers) {
            transfers[*pc].1 = (0..frame.registers)
                .fold(RegisterSet::default(), |mask, register| {
                    mask | register_bit(frame.base + register)
                });
        }
        // A returning instruction continues at the function's terminal `Return` where it has
        // one, whose register then holds its value; otherwise it completes the activation.
        let terminal = self.instructions.len().checked_sub(1).filter(|terminal| {
            matches!(
                Operation::<u64, ()>::of(self.instructions[*terminal]),
                Some(Operation::Return { .. })
            )
        });
        let (starts, successors, returning) = self.successor_graph(terminal);
        if let Some(terminal) = terminal {
            for pc in returning {
                transfers[pc].1 |= register_bit(self.instructions[terminal].register_a());
            }
        }
        let live = quench_runtime::compile::liveness::analyze_graph(
            &transfers,
            &starts,
            &successors,
            &[],
            |pc| masks[pc],
        );
        Some(std::borrow::Cow::Owned(RegisterMasks::new(live)))
    }

    /// The masks of each frame: the registers its suspended caller keeps across its call, and the
    /// callee's own root masks.
    fn frame_masks<'a>(
        &self,
        program: &'a quench_runtime::ResidualProgram,
        caller_masks: &'a quench_runtime::compile::liveness::RegisterMasks,
    ) -> Option<(
        Vec<quench_runtime::compile::liveness::RegisterSet>,
        Vec<&'a quench_runtime::compile::liveness::RegisterMasks>,
    )> {
        use quench_runtime::compile::liveness::{RegisterSet, register_bit};
        let mut suspended: Vec<RegisterSet> = Vec::with_capacity(self.frames.len());
        let mut callees = Vec::with_capacity(self.frames.len());
        for frame in &self.frames {
            let (parent, outer) = match frame.parent {
                None => (caller_masks, RegisterSet::default()),
                Some(parent) => (callees[parent], suspended[parent]),
            };
            let call = frame.call as usize;
            let around = parent.get(call)?
                | (parent.get(call + 1).unwrap_or_default()
                    & !frame.result.map_or_else(RegisterSet::default, |result| {
                        register_bit(result - frame.parent_base(&self.frames))
                    }));
            suspended.push(outer | around.checked_shl(u32::from(frame.parent_base(&self.frames)))?);
            callees.push(
                program
                    .register_root_masks(frame.target.function)
                    .filter(|masks| !masks.is_windowed())?,
            );
        }
        Some((suspended, callees))
    }

    /// The mask of each origin: the caller's own, or an inlined instruction's within its frame.
    fn origin_masks(
        &self,
        caller_masks: &quench_runtime::compile::liveness::RegisterMasks,
        suspended: &[quench_runtime::compile::liveness::RegisterSet],
        callees: &[&quench_runtime::compile::liveness::RegisterMasks],
    ) -> Option<Vec<quench_runtime::compile::liveness::RegisterSet>> {
        self.origins
            .iter()
            .map(|origin| match *origin {
                Origin::Caller(pc) => caller_masks.get(pc as usize),
                Origin::Inlined { frame, pc } => Some(
                    suspended[frame]
                        | callees[frame]
                            .get(pc as usize)?
                            .checked_shl(u32::from(self.frames[frame].base))?,
                ),
            })
            .collect::<Option<Vec<_>>>()
    }

    /// The successor table of the instructions: their starts and successors, and the returning
    /// instructions that continue at `terminal` (when there is one).
    fn successor_graph(&self, terminal: Option<usize>) -> (Vec<usize>, Vec<usize>, Vec<usize>) {
        let mut starts = Vec::with_capacity(self.instructions.len() + 1);
        let mut successors = Vec::new();
        let mut returning = Vec::new();
        for (pc, instruction) in self.instructions.iter().enumerate() {
            starts.push(successors.len());
            if instruction.returns_from_frame() {
                if let Some(terminal) = terminal {
                    returning.push(pc);
                    successors.push(terminal);
                }
                continue;
            }
            if let Some(frame) = self.markers.iter().position(|marker| *marker == pc) {
                successors.extend(self.frames[frame].alternative);
            }
            // The one successor table: a branch table continues at every one of its entries.
            quench_runtime::bytecode::for_each_instruction_successor(
                pc,
                *instruction,
                |successor| successors.push(successor),
            );
        }
        starts.push(successors.len());
        (starts, successors, returning)
    }
}

pub(crate) use crate::compiled::tier_policy::MAX_UNIT_INLINED_INSTRUCTIONS;
/// How deep calls nest inside a unit: JSC's inlining depth (`maximumInliningDepth`).
const MAX_INLINING_DEPTH: usize = 5;

/// The unit PCs occupied by a call's alternatives, including each admission marker.
/// Returning calls continue at an existing completion; they add no synthetic `Return`.
fn call_length(alternatives: &[InlinedPlan]) -> u32 {
    alternatives
        .iter()
        .map(|callee| 1 + callee.plan.length(false))
        .sum()
}

/// The canonical caller completion a terminal call may use without replaying the call.
// HAND-WRITTEN [Operation Return]
// Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
// Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
fn terminal_return(code: &[WideInstruction]) -> Option<usize> {
    code.len().checked_sub(1).filter(|pc| {
        matches!(
            Operation::<u64, ()>::of(code[*pc]),
            Some(Operation::Return { .. })
        ) && code[*pc].result_flags() == 0
    })
}

/// Whether the staged decode makes `instruction` a throw of its first operand (`Throw`).
// HAND-WRITTEN [Operation Throw]
// Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
// Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
fn throws(instruction: WideInstruction) -> bool {
    matches!(
        crate::compiled::decoded(instruction),
        Some(quench_runtime::staged::Operation::Throw { .. })
    )
}

/// Whether an inlined callee's `instruction` renames to the unit's registers
/// (`osr_loop::renamed`): its operands are registers or constants. The plan decides it, so a
/// unit it plans always emits.
fn renamable(instruction: WideInstruction) -> bool {
    match instruction.op() {
        _ if quench_runtime::staged::Operation::<u64, ()>::is_unit_rewritten(instruction) => true,
        _ if site_field_read(instruction) => true,
        _ => {
            let plain = if super::osr_loop::inlined_returning(instruction) {
                WideInstruction::new(
                    instruction.op(),
                    instruction.result_register(),
                    instruction.b(),
                    instruction.c(),
                    instruction.imm(),
                )
            } else {
                instruction
            };
            super::osr_loop::renamed(plain, &|register| register, 0, &|target| Some(target))
                .is_some()
        }
    }
}

/// Whether `instruction` reads a field through its lookup site (`FieldLookup::Site`, a nested
/// lookup's), returning or not: the site keeps its base, which the lowering renames, so the record
/// keeps its operands and only its result register renames.
// HAND-WRITTEN [Operation GetField]
// Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
// Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
fn site_field_read(instruction: WideInstruction) -> bool {
    matches!(
        crate::compiled::decoded_completed(instruction),
        Some(quench_runtime::staged::Operation::GetField { .. })
    ) && matches!(instruction.field_lookup(), Some(FieldLookup::Site(_)))
}

/// The unit PCs an inlined callee instruction takes: a completion of the call (a `Return`, or
/// an instruction that computes and returns) adds the result's move and the jump past the call.
fn completion_length(instruction: WideInstruction) -> u32 {
    quench_runtime::bytecode::unfold::length(
        instruction,
        quench_runtime::bytecode::unfold::Completion::Always,
        false,
    )
}

fn decoded(function: &Function) -> Vec<WideInstruction> {
    function
        .code
        .iter()
        .map(|packed| function.widened(*packed))
        .collect()
}

/// A function's code as the unit splices it: per PC, the call it inlines there, if any.
struct Plan {
    code: Vec<WideInstruction>,
    /// Per PC, the callees its call inlines, as a switch on the callee; empty for none.
    calls: Vec<Vec<InlinedPlan>>,
    /// Whether a call the plan does not inline has run (its site linked a target): an
    /// inlined callee's never-run call is an exit of the unit, one that runs is not.
    blocked: bool,
    /// Per PC, the register and identity of the forwarding native an inlined call through it
    /// guards; its instruction in `code` is then the call of the function it calls.
    through_call: Vec<Option<(Register, Value)>>,
}

struct InlinedPlan {
    target: CallTarget,
    recovery: CallRecovery,
    /// The callee's register 0 in the unit.
    base: u32,
    registers: u16,
    plan: Plan,
}

impl Plan {
    /// The unit PCs the function takes where `root` keeps its own instructions; an inlined
    /// callee's completions add their moves and jumps.
    fn length(&self, root: bool) -> u32 {
        self.lengths(root).sum()
    }

    /// The unit PCs each instruction takes, in order.
    fn lengths(&self, root: bool) -> impl Iterator<Item = u32> + '_ {
        self.code
            .iter()
            .zip(&self.calls)
            .enumerate()
            .map(move |(pc, (instruction, calls))| match calls.as_slice() {
                [] if root => 1,
                [] => completion_length(*instruction),
                alternatives => call_length(alternatives) + u32::from(self.keeps_call(pc, root)),
            })
    }

    /// Whether the caller's call at `pc` keeps its own `Call` after its last alternative, which
    /// a callee none of several alternatives matched takes, not a leave of the unit.
    fn keeps_call(&self, pc: usize, root: bool) -> bool {
        root && self.calls[pc].len() > 1 && self.through_call[pc].is_none()
    }
}

struct Planner<'t, 'f> {
    program: &'t quench_runtime::ResidualProgram,
    targets: &'t dyn Fn(u32, u32) -> Vec<CallTarget>,
    body: &'t dyn Fn(u32) -> Option<&'f Function>,
    registers: u32,
    budget: usize,
    /// The longest callee body one call inlines (`LaneBody::max_inlined_instructions`).
    max_inlined: usize,
    /// The loop trip counts the caller's run observed, by function and loop header.
    trips: &'t dyn Fn(u32, u32) -> Option<u64>,
    /// The expected executions of the call being planned, relative to the caller's entry.
    weight: u64,
    /// The calls from the caller to the one being planned, by PC and callee.
    path: weights::SitePath,
    choice: weights::Choice,
}

impl Planner<'_, '_> {
    /// The plan of `function`'s `code`, its calls inlined where the budget allows. A callee
    /// is inlined only whole: every call of its own inlined too.
    fn plan(
        &mut self,
        function: u32,
        mut code: Vec<WideInstruction>,
        strict: bool,
        depth: usize,
    ) -> Plan {
        let mut blocked = false;
        let mut through_call = vec![None; code.len()];
        let mut called = Vec::new();
        let site_weights = weights::loop_weights(&code, &|header| (self.trips)(function, header));
        let calls = code
            .iter()
            .enumerate()
            .map(|(pc, instruction)| {
                // A call through a forwarding native inlines as the call of the function it calls.
                let through = self.through_call(function, pc as u32, *instruction);
                // Strict terminal calls retain the VM's proper-tail-call policy.
                // A root completion must name a real Return, never the completed Call.
                let (calls, ran) = if Operation::<u64, ()>::is_plain_call(*instruction)
                    && instruction.returns_from_frame()
                    && (strict || (depth == 0 && terminal_return(&code).is_none()))
                {
                    (Vec::new(), true)
                } else {
                    self.inline(
                        function,
                        pc as u32,
                        through.map_or(*instruction, |(call, _)| call),
                        depth,
                        through.is_some(),
                        self.weight.saturating_mul(site_weights[pc]),
                    )
                };
                blocked |= calls.is_empty() && ran;
                if let Some((call, native)) = through.filter(|_| !calls.is_empty()) {
                    called.push((pc, call));
                    through_call[pc] = Some(native);
                }
                calls
            })
            .collect();
        for (pc, call) in called {
            code[pc] = call;
        }
        Plan {
            code,
            calls,
            blocked,
            through_call,
        }
    }

    /// The call at `pc` of `function` as the call of the function it forwards to, where its
    /// site called its targets through a forwarding native (`CalleeBinding::Forwarded`): the
    /// receiver is the callee and the first argument the receiver. With the native's register
    /// and identity, which the inlined call guards.
    fn through_call(
        &self,
        function: u32,
        pc: u32,
        instruction: WideInstruction,
    ) -> Option<(WideInstruction, (Register, Value))> {
        let imm = instruction.imm();
        let (base, count) = (
            ImmediateLayout::call_window_base(imm),
            ImmediateLayout::argument_count(imm),
        );
        (Operation::<u64, ()>::is_plain_call(instruction)
            && count > 0
            && !instruction.direct_eval()
            && !instruction.parameter_eval())
        .then_some(())?;
        let through = (self.targets)(function, pc)
            .into_iter()
            .find_map(CallTarget::through)?;
        let call = super::meaning_compiled::call_record(
            instruction.a(),
            instruction.register_c(),
            base,
            ImmediateLayout::call_immediate(base + 1, count - 1, false, false),
        );
        Some((call, (instruction.register_b(), through)))
    }
}

/// Whether every instruction of an inlined callee renames, and one of them completes it (a
/// multi-instruction completion or a returning call).
fn lowerable(code: &[WideInstruction]) -> bool {
    code.iter()
        .all(|instruction| inlinable(*instruction, InlineScope::Lane) && renamable(*instruction))
        && code.iter().any(|instruction| {
            completion_length(*instruction) > 1
                || (Operation::<u64, ()>::is_plain_call(*instruction)
                    && instruction.returns_from_frame())
        })
}

#[path = "lane_unit/emit.rs"]
mod emit;
pub(crate) use emit::{unit, with_budget, with_trips};

#[cfg(test)]
#[path = "lane_unit/tests.rs"]
pub(crate) mod tests;
