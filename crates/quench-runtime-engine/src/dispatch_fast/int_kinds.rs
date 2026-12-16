//! Int32 facts of a function's view (D1/D2 of the cheap-ops design): which registers hold an
//! int32 before each instruction, so an operator record reading only such registers runs a form
//! with no tag tests (`operator_row`'s `OPERANDS_PROVEN*`).
//!
//! The facts are the one fact engine's (`staged::region_facts`): the open-world abstract
//! solve of the function's staged rows, each fact with its binding time.
//! - `Static`: an int32 by the rows alone.
//! - `Stable`: an int32 while no counter step (`i++`) overflows int32, and a Number always. The
//!   interpreter checks it where it is defined, never where it is read: the overflowing update
//!   runs the VM's increment (`Vm::inc_dec_value` or the general loop's `IncDec` arm), which
//!   retires every speculating record of the VM to its checked form before the double is written
//!   (`Vm::retire_int_speculation`), as the lane does after native code
//!   (`admission::retire_after_native`).
//! - `Dynamic`: anything else, including every register live at the function's entry.
//!
//! The facts hold only where every write of a register goes through its function's instructions,
//! which the view's own constraints give: no dynamic scope access (a direct `eval` or `with`),
//! no superinstructions (whose nested writes the solve does not decode), and a liveness mask that
//! names the entry-live registers precisely (not windowed).
use quench_runtime::bitset::BitSet;
use quench_runtime::bytecode::{Function, ImmediateRole, Register, WideInstruction};
use quench_runtime::compile::liveness::RegisterMasks;
use quench_rows::{Dep, Stable};
use quench_runtime::staged::{
    int32_facts::Demand,
    meaning_facts::reads_operator_operands,
    region_facts::{Int32Holds, OPERAND_KINDS, RegionFacts},
};
use quench_runtime::staged::lifetime::PlacementColumns;
use quench_runtime::value::Value;

pub(crate) use crate::compiled::lane_words::note_retired;

/// The largest solve a view pays for: pcs times the registers the solve's frame carries. The
/// solve's work grows with both (every block entry and edge holds a whole frame), while the facts
/// pay only where operator records run them often: past this, a run-once script body, an async
/// driver loop or a giant dispatch switch costs more to solve than its facts return (JetStream
/// harness, no-JIT, Dec 13: the driver's top level, 1,571 pcs by 129 registers, and its `start`,
/// 920 by 158, cost ~650M Ir a row; the hot functions of the rows stay under 76K).
const MOST_SOLVED: usize = 1 << 17;

/// The solve owns the facts. The view only selects registers whose facts it may use.
pub(crate) struct IntKinds {
    region: RegionFacts,
    permitted: BitSet,
}

impl IntKinds {
    /// The folding value of `register`'s int32 fact before `pc`; `None` is `Dyn`.
    pub(crate) fn int32(&self, pc: usize, register: Register) -> Option<Stable<Int32Holds, Dep>> {
        if self.permitted.contains(register.index()) {
            self.region.int32(pc, register.index())
        } else {
            None
        }
    }

    pub(crate) fn speculative(&self) -> Box<[u16]> {
        let Some(registers) = self.region.speculative_registers(&self.permitted) else {
            return Box::new([]);
        };
        registers.iter().map(|register| register as u16).collect()
    }

    /// Whether `register` holds an int32 before the instruction at `pc` while speculation stands.
    pub(crate) fn proven(&self, pc: usize, register: Register) -> bool {
        self.int32(pc, register).is_some()
    }

    /// Whether the int32 fact of `register` before `pc` rests on the speculative operand kinds.
    pub(crate) fn speculating_at(&self, pc: usize, register: Register) -> bool {
        self.int32(pc, register)
            .is_some_and(|fact| fact.dependency() == OPERAND_KINDS)
    }
}

/// The registers `masks` covers per pc, `None` for a windowed mask.
pub(crate) fn covered(masks: &RegisterMasks) -> Option<usize> {
    match masks {
        RegisterMasks::Narrow(_) => Some(u64::BITS as usize),
        RegisterMasks::Half(_) => Some(u128::BITS as usize),
        RegisterMasks::Wide(_) => {
            Some(quench_runtime::compile::liveness::RegisterSet::BITS as usize)
        }
        RegisterMasks::Windowed { .. } => None,
    }
}

/// The int32 facts of `function` (index `index`, decoded as `decoded`), over its program's
/// `constants`, with its liveness `masks`; `None` where the function admits none (module
/// documentation), where no row of it reads one (`reads_operator_operands`), where its solve would cost
/// more than `MOST_SOLVED`, or where no solve is possible. Allocation proofs survive even without an int32 proof. `speculate` admits `Stable` facts; with
/// handlers (exception edges, which the solve does not follow) a register is followed only where
/// its fact holds at every reached pc.
pub(crate) fn analyze<'live>(
    (function, index): (&Function, u32),
    (decoded, records): (&[WideInstruction], &[quench_runtime::vm::engine_types::RecordDraft]),
    constants: &[Value],
    masks: impl FnOnce() -> Option<&'live RegisterMasks>,
    dynamic_scope: bool,
    native_exits: bool,
    speculate: bool,
) -> Option<(Option<IntKinds>, PlacementColumns)> {
    let registers = usize::from(function.registers);
    if dynamic_scope
        || decoded.is_empty()
        || decoded.len().checked_mul(registers)? > MOST_SOLVED
        || !decoded.iter().copied().any(reads_operator_operands)
        || decoded.iter().any(|instruction| {
            instruction.op().immediate_role() == ImmediateRole::SuperinstructionIndex
        })
    {
        return None;
    }
    let handlers = !function.handlers.is_empty();
    if !handlers && !native_exits && !needs_operand_solve(decoded, records) {
        return None;
    }
    let masks = masks()?;
    let width = covered(masks)?.min(registers);
    let demand = if handlers || native_exits {
        Demand::Frame
    } else {
        Demand::ReactiveOperands(masks)
    };
    let (region, placements) = solve((function, index), constants, decoded, speculate, demand);
    Some((kinds_of(region, width, decoded.len(), handlers), placements))
}

/// A composed head has its own handler. Its other links remain independent
/// entry points, so only the head drops its operand demand. Placement readers
/// still need the solve even when every operator has been composed.
fn needs_operand_solve(
    decoded: &[WideInstruction],
    records: &[quench_runtime::vm::engine_types::RecordDraft],
) -> bool {
    decoded.iter().enumerate().any(|(pc, &instruction)| {
        reads_operator_operands(instruction) && records[pc].kind().image().as_pair().is_none()
    }) || quench_runtime::staged::region_facts::has_allocation(decoded)
}

/// Only immediate constants can enter the open solve as known words.
fn solve(
    (function, index): (&Function, u32),
    constants: &[Value],
    decoded: &[WideInstruction],
    speculate: bool,
    demand: Demand<'_>,
) -> (RegionFacts, PlacementColumns) {
    let constant_at = |at: usize| {
        constants
            .get(at)
            .filter(|value| {
                value.as_number().is_some()
                    || value.as_bool().is_some()
                    || value.is_null()
                    || value.is_undefined()
            })
            .map(|&value| quench_runtime::staged::Constant::untyped(value))
    };
    let context = quench_runtime::staged::DecodeContext {
        constant_at: Some(&constant_at),
        ..quench_runtime::staged::DecodeContext::EMPTY
    };
    RegionFacts::solve_open((function, index), context, decoded, speculate, demand)
}

/// A handler can enter without following a solved edge. Only then does a
/// register need proof at every reached position. Otherwise each read asks
/// for its own proof, so the mask only needs to bound the register index.
fn kinds_of(region: RegionFacts, width: usize, pcs: usize, handlers: bool) -> Option<IntKinds> {
    if !region.has_int32() {
        return None;
    }
    let permitted = BitSet::from_fn(width, |register| {
        !handlers || (0..pcs).all(|pc| !region.reaches(pc) || region.int32(pc, register).is_some())
    });
    (!permitted.is_empty()).then_some(IntKinds { region, permitted })
}
