use crate::bytecode::{FieldSite, Function, Register, Superinstruction, WideInstruction};

/// A set of registers, one bit each: the uses, definitions and live registers liveness
/// derives, and the root masks a collection reads.
pub use set::RegisterSet;
mod set;

pub(crate) mod budget;
pub(crate) mod buffers;
mod masks;
mod solve;
pub(crate) mod windows;
// The interpreter runs raw webs once their opcode forms land (`raw-registers-design.md`).
mod methods;
pub(crate) mod raw_webs;
mod roots;
mod transfer;
pub use masks::RegisterMasks;
pub(crate) use roots::live_masks;
#[cfg(test)]
pub(crate) use roots::mark_register_roots;
pub(crate) use roots::{derive_entry_live_keeping, register_roots_from};
use solve::LiveMask;
pub use solve::{
    add_suspended_exception_roots, analyze_graph, analyze_transfers, analyze_wide_with,
};
pub(crate) use transfer::{Window, uses, window_transfers};
pub use transfer::{definitions, register_bit, transfer};

/// The registers a `RegisterSet` covers. Liveness, and with it root maps, register promotion
/// and move coalescing, covers only functions whose registers fit.
pub const ROOT_MAP_REGISTERS: u16 = RegisterSet::BITS as u16;

/// Whether `register` is in `set`; a register past the set's width never is.
#[inline(always)]
pub fn register_in(set: RegisterSet, register: usize) -> bool {
    register < RegisterSet::BITS as usize && set.contains(register)
}

/// Whether `set`, a live set, proves `register` dead: it covers the register and leaves it
/// out. A register past the set's width may be live.
#[inline(always)]
pub fn register_dead(set: RegisterSet, register: usize) -> bool {
    register < RegisterSet::BITS as usize && !register_in(set, register)
}

pub(crate) type MethodSite = (u32, u16, Vec<Register>, Option<(u32, u16)>);

/// The argument registers of each method site, by site index: the compiler's site specs, or
/// a finished program's site table.
pub(crate) trait MethodArguments {
    fn arguments(&self, site: usize) -> &[Register];
}

/// Whether the `Call` `instruction` at `pc` writes its result to a register (no result flags)
/// that is dead after the call, under `live`: a lane call may let the callee skip building a
/// result nothing reads (`ImmediateLayout::LANE_CALL_RESULT_UNUSED_FLAG`).
pub fn call_result_dead(instruction: WideInstruction, pc: usize, live: &RegisterMasks) -> bool {
    instruction
        .op()
        .traits()
        .has(crate::bytecode::Traits::PLAIN_CALL)
        && instruction.result_flags() == 0
        && live.get(pc + 1).is_some_and(|after| {
            register_dead(
                after,
                usize::from(instruction.a() & crate::bytecode::REGISTER_MASK),
            )
        })
}

pub(crate) fn analyze(
    function: &Function,
    methods: &(impl MethodArguments + ?Sized),
    fields: &[FieldSite],
    superinstructions: &[Superinstruction],
) -> Option<Vec<RegisterSet>> {
    buffers::analyze_with(
        function,
        methods,
        fields,
        superinstructions,
        &mut buffers::Scratch::default(),
    )
}

/// Each instruction's (uses, definitions) register masks, for a function whose registers fit
/// the masks; liveness iterates only the live sets over this fixed table.
pub(crate) fn transfers(
    function: &Function,
    methods: &(impl MethodArguments + ?Sized),
    fields: &[FieldSite],
    superinstructions: &[Superinstruction],
) -> Option<Vec<(RegisterSet, RegisterSet)>> {
    let mut table = Vec::new();
    buffers::transfers_into(function, methods, fields, superinstructions, &mut table)
        .then_some(table)
}

/// The registers live after the instruction at `pc`: those live before any of its successors.
pub(crate) fn live_out(
    successors: &crate::bytecode::Successors,
    live: &[RegisterSet],
    pc: usize,
) -> RegisterSet {
    successors
        .at(pc)
        .fold(RegisterSet::default(), |output, (successor, _)| {
            output | live.get(successor).copied().unwrap_or_default()
        })
}

#[cfg(test)]
mod tests;
