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
use quench_runtime::bytecode::{Function, ImmediateRole, WideInstruction};
use quench_runtime::compile::liveness::RegisterMasks;
use quench_runtime::staged::{meaning_facts::reads_int32_facts, region_facts::RegionFacts};
use quench_runtime::typed_ir::BindingTime;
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
    speculative: BitSet,
}

impl IntKinds {
    pub(crate) fn of(&self, pc: usize, register: u16) -> BindingTime {
        if self.permitted.contains(usize::from(register)) {
            self.region.int32(pc, usize::from(register))
        } else {
            BindingTime::Dynamic
        }
    }

    pub(crate) fn speculative(&self) -> impl Iterator<Item = u16> + '_ {
        self.speculative.iter().map(|register| register as u16)
    }

    /// Whether `register` holds an int32 before the instruction at `pc` while speculation stands.
    pub(crate) fn proven(&self, pc: usize, register: u16) -> bool {
        self.of(pc, register) != BindingTime::Dynamic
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
/// documentation), where no row of it reads one (`reads_int32_facts`), where its solve would cost
/// more than `MOST_SOLVED`, or where none is proved. `speculate` admits `Stable` facts; with
/// handlers (exception edges, which the solve does not follow) a register is followed only where
/// its fact holds at every reached pc.
pub(crate) fn analyze(
    (function, index): (&Function, u32),
    decoded: &[WideInstruction],
    constants: &[Value],
    masks: Option<&RegisterMasks>,
    dynamic_scope: bool,
    speculate: bool,
) -> Option<IntKinds> {
    let registers = usize::from(function.registers);
    let width = covered(masks?)?.min(registers);
    if dynamic_scope
        || decoded.is_empty()
        || decoded.len().checked_mul(registers)? > MOST_SOLVED
        || !decoded.iter().copied().any(reads_int32_facts)
        || decoded.iter().any(|instruction| {
            instruction.op().immediate_role() == ImmediateRole::SuperinstructionIndex
        })
    {
        return None;
    }
    let region = solve((function, index), constants, decoded, speculate);
    kinds_of(region, width, decoded.len(), !function.handlers.is_empty())
}

/// Only immediate constants can enter the open solve as known words.
fn solve(
    (function, index): (&Function, u32),
    constants: &[Value],
    decoded: &[WideInstruction],
    speculate: bool,
) -> RegionFacts {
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
    RegionFacts::solve_open((function, index), context, decoded, speculate)
}

/// A handler can enter without following a solved edge. In that case one
/// reachable, unproved position rules out the register for this entire view.
fn register_kind(region: &RegionFacts, register: usize, pcs: usize, handlers: bool) -> BindingTime {
    let mut kind = BindingTime::Dynamic;
    for pc in 0..pcs {
        match region.int32(pc, register) {
            BindingTime::Dynamic if handlers && region.reaches(pc) => return BindingTime::Dynamic,
            BindingTime::Dynamic => continue,
            BindingTime::Stable => kind = BindingTime::Stable,
            fact if kind == BindingTime::Dynamic => kind = fact,
            _ => {}
        }
        if !handlers && (kind == BindingTime::Stable || region.speculated().is_empty()) {
            break;
        }
    }
    kind
}

fn kinds_of(region: RegionFacts, width: usize, pcs: usize, handlers: bool) -> Option<IntKinds> {
    let mut speculative = BitSet::new(width);
    let permitted = BitSet::from_fn(width, |register| {
        let kind = register_kind(&region, register, pcs, handlers);
        if kind == BindingTime::Stable {
            speculative.insert(register);
        }
        kind != BindingTime::Dynamic
    });
    (!permitted.is_empty()).then_some(IntKinds {
        region,
        permitted,
        speculative,
    })
}
