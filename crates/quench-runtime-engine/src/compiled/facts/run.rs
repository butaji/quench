//! The fixpoint of `transfer` over the control-flow graph, and the replay of its rows: the one
//! analysis, which every consumer of a type, a range or a length relation reads.

use super::lengths::Relations;
use super::ranges::{self, Edge};
use super::{
    Contract, Facts, Flow, INLINE_ANALYSIS_ITEMS, Observed, hold_contracts, join_types,
    meet_relations, set, transfer_observed,
};
#[allow(unused_imports)]
use crate::ext_traits::*;

#[path = "run/enter.rs"]
mod enter;
#[path = "run/fixpoint.rs"]
mod fixpoint;
#[path = "run/head_pcs.rs"]
mod head_pcs;
use enter::enter_model;
pub(crate) use fixpoint::analyze_text;
use head_pcs::heads;
use quench_runtime::bytecode::{
    Constant, ControlFlowLayout, Register, ResidualProgram, WideInstruction,
};
use quench_runtime::typed_ir::{IntRange, Type, WIDENING_ROUNDS};
use quench_runtime::vm::operations::NumberRelation;
use std::cell::{Cell, RefCell};

/// The abstract state of a run at one point: the registers' types (a range is a type), and the
/// length relations a unit-proving run tracks beside them.
#[derive(Clone)]
pub(crate) struct Point {
    pub(crate) types: smallvec::SmallVec<[Type; INLINE_ANALYSIS_ITEMS]>,
    pub(crate) relations: Relations,
}

/// The unit a run proves the ranges of: its inlined frames, whose arguments the markers pass,
/// and the element accesses whose index it bounds.
#[derive(Clone, Copy)]
pub(crate) struct Model<'a> {
    pub(crate) program: &'a ResidualProgram,
    pub(crate) unit: &'a super::super::lane_unit::Unit,
    /// The PCs a previous body left at (`Lowering::generic`): their rows are unknown, and their
    /// instructions run guest code.
    pub(crate) generic: &'a [usize],
    /// Whether the element access at a PC reads or writes a hoisted view, whose miss leaves the
    /// body (`Lowering::hoisted_access`).
    pub(crate) dense: &'a dyn Fn(usize) -> bool,
}

/// What a run assumes beyond the program text.
#[derive(Clone, Copy)]
pub(crate) struct Seeds<'a> {
    /// The guarded block input contracts the fixed point keeps.
    pub(crate) contracts: &'a [Contract],
    /// The element reads observed or known to hold integers or Numbers.
    pub(crate) observed: Observed<'a>,
    /// The registers the entry guards to a range narrower than int32 (`Lowering::guard_entering_ranges`).
    pub(crate) entering: &'a [(Register, IntRange)],
    /// The unit the run proves ranges of; a type-only run has none and tracks no relations.
    pub(crate) model: Option<Model<'a>>,
    /// The PCs (ascending) of the products no consumer reads the sign of a zero of
    /// (`Lowering::signless_products`): where operands of ranges make a negative zero possible,
    /// the result is still an integer of their product's range.
    pub(crate) signless: &'a [usize],
}

impl<'a> Seeds<'a> {}

/// The program text a run reads.
pub(crate) struct Text<'a> {
    pub(crate) entry: usize,
    pub(crate) instructions: &'a [WideInstruction],
    pub(crate) leaders: &'a quench_runtime::dataflow::BitSet,
    pub(crate) constants: &'a [Constant],
    pub(crate) written: &'a dyn Fn(WideInstruction) -> super::Writes,
    pub(crate) own_shape: &'a dyn Fn(usize) -> Option<(Register, u32)>,
    pub(crate) native_calls: bool,
    /// The exception edges native code takes (`lane_region::catches`), ascending by PC.
    pub(crate) raises: &'a [Raise],
}

/// An exception edge: the raising instruction's PC, its handler's block and the register the
/// handler binds the thrown value to, if any. The handler is entered in the state before the
/// instruction, a call's register untouched, with the bound register holding any value.
pub(crate) type Raise = (usize, usize, Option<Register>);

impl Point {
    /// The state at the entry: the checked inputs, an int32 one taking the range the entry
    /// guards where it has one.
    fn entering(initial: &[Type], seeds: Seeds<'_>) -> Self {
        let mut types: smallvec::SmallVec<[Type; INLINE_ANALYSIS_ITEMS]> =
            initial.iter().copied().collect();
        for &(register, range) in seeds.entering {
            if let Some(slot) = types.get_mut(usize::from(register))
                && let Some(narrowed) = slot.int_range().and_then(|known| known.intersect(range))
            {
                *slot = Type::int(narrowed);
            }
        }
        let relations = seeds
            .model
            .map_or_else(Relations::default, |_| Relations::new(initial.len()));
        Self { types, relations }
    }

    /// The state on the edge of the comparison `instruction` that is taken where it is `truth`.
    /// An edge no value reaches keeps what it has: the lowering still branches to it.
    fn refine(&mut self, constants: &[Constant], instruction: WideInstruction, truth: bool) {
        let Some(relation) = NumberRelation::from_operator(instruction.binary_operator_field())
        else {
            return;
        };
        let operands = [instruction.operand_b(), instruction.operand_c()];
        self.relations
            .bound(ranges::effective_relation(relation, truth), operands);
        let Edge::Refined(refined) = Edge::of(
            &ranges::lookup(&self.types, constants),
            relation,
            truth,
            operands,
        ) else {
            return;
        };
        for (operand, range) in operands.into_iter().zip(refined) {
            if let Some(register) = operand.register_index() {
                set(&mut self.types, register, Type::int(range));
            }
        }
    }

    /// Whether the int32 arithmetic or step of `instruction` is exact in int32 here, whatever
    /// int32 operands reach it.
    pub(crate) fn overflow_free(
        &self,
        constants: &[Constant],
        instruction: WideInstruction,
    ) -> bool {
        ranges::exact(&ranges::lookup(&self.types, constants), instruction)
            .is_some_and(|range| range.fits_int32())
    }

    /// Whether `register` holds a Number at this point on every path into it (`Type::NUMBER`).
    pub(crate) fn holds_number(&self, register: Register) -> bool {
        self.types
            .get(usize::from(register))
            .is_some_and(|ty| ty.is_subtype(Type::NUMBER))
    }

    /// Whether `register` holds an int32 at this point on every path into it (`Type::INT32`).
    pub(crate) fn holds_int32(&self, register: Register) -> bool {
        self.types
            .get(usize::from(register))
            .is_some_and(|ty| ty.is_subtype(Type::INT32))
    }
}

impl Model<'_> {
    /// The inlined call whose marker is `pc` initializes the callee's registers: its window is
    /// unknown, and each passed argument is a copy of the caller's register.
    fn enter_frame(&self, pc: usize, point: &mut Point) {
        let Some(frame) = self
            .unit
            .markers
            .iter()
            .position(|marker| *marker == pc)
            .map(|index| self.unit.frames[index])
        else {
            return;
        };
        for register in frame.base..frame.base + frame.registers {
            set(&mut point.types, register, Type::ANY);
            point.relations.kill(register);
        }
        for (to, from) in
            frame.passed_registers(self.program.function(frame.target.function as usize))
        {
            let copied = point
                .types
                .get(usize::from(from))
                .copied()
                .unwrap_or(Type::ANY);
            set(&mut point.types, to, copied);
            point.relations.copy(to, from);
        }
    }
}

/// The state after the instruction at `pc` of a run, and where control goes.
fn step(point: &mut Point, text: &Text<'_>, seeds: Seeds<'_>, pc: usize) -> Flow {
    let instruction = text.instructions[pc];
    if let Some(model) = seeds.model {
        enter_model(&model, point, text, pc, instruction);
    }
    // A direct own read proves its receiver before defining its result.
    // If result and receiver alias, transfer kills that refinement.
    if let Some((register, shape)) = (text.own_shape)(pc) {
        set(&mut point.types, register, Type::direct_object(shape));
    }
    let signless = seeds
        .signless
        .binary_search(&pc)
        .is_ok()
        .then(|| ranges::signless_range(&ranges::lookup(&point.types, text.constants), instruction))
        .flatten();
    let flow = transfer_observed(
        &mut point.types,
        instruction,
        text.constants,
        text.written,
        text.native_calls,
        seeds.observed.at(pc),
    );
    if let Some(range) = signless {
        set(
            &mut point.types,
            instruction.result_register(),
            Type::int(range),
        );
    }
    flow
}

/// The block led by `leader` run from `point`, where `visit` sees the state before each
/// instruction; the PC of its last instruction and where control goes from it.
fn run_block(
    point: &mut Point,
    text: &Text<'_>,
    seeds: Seeds<'_>,
    leader: usize,
    mut visit: impl FnMut(usize, &Point),
) -> (usize, Flow) {
    let mut pc = leader;
    loop {
        visit(pc, point);
        let flow = step(point, text, seeds, pc);
        let next = pc + 1;
        if !matches!(flow, Flow::Next)
            || next >= text.instructions.len()
            || text.leaders.contains(next)
        {
            return (pc, flow);
        }
        pc = next;
    }
}

impl Facts {
    /// Each reachable block replayed from its row, as the fixed point ran it: `visit` sees the
    /// state before each instruction.
    pub(crate) fn replay(
        &self,
        text: &Text<'_>,
        seeds: Seeds<'_>,
        mut visit: impl FnMut(usize, &Point),
    ) {
        for start in (0..text.instructions.len()).filter(|pc| self.at(*pc).is_some()) {
            let mut point = self.point_at(start);
            run_block(&mut point, text, seeds, start, &mut visit);
        }
    }
}
