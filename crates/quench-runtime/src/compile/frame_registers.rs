//! Plain frame locals (`Function::plain_local_slots`) whose every access is a plain load, a
//! plain store, a dead-zone opening or an operand read move into registers of their own. A function left addressing no frame slot runs without a frame in a lane
//! (`CallPlan::registers_only`). A plain slot has no observer but these accesses, its dead
//! zone is never read, and its frame storage is reached only through them, so the register
//! holds exactly what the slot would; opening its dead zone writes nothing anyone reads.

use super::CompileScratch;
use super::early::ARGUMENTS;
use super::liveness::ROOT_MAP_REGISTERS;
use super::rewrite::relocate;

use crate::bytecode::initialization;
use crate::bytecode::{
    EvalBindingLocation, Function, ImmediateRole, Instr, InstructionField, Op, Operand,
    REGISTER_MASK, REGISTER_MOVE, Register, Superinstruction, ThrownValueSlot, Traits,
    WITH_ENTER_BINDING, WideInstruction, the_op,
};

const LOAD_CONST_OP: Op = the_op(Traits::CONSTANT_LOAD);
use super::rewrite::NOP;
/// The ops that reach a closure's or an environment's slots, which a frame's own accesses do not see.
const ENVIRONMENT_REACHING: Traits = Traits::MAKES_CLOSURE
    .union(Traits::ENV_LOCAL_LOAD)
    .union(Traits::ENV_LOCAL_STORE)
    .union(Traits::ENVIRONMENT_CLONE);

/// The by-name accesses of an identifier: a name operation whose atom immediate names the identifier.
/// `NAME_OPERATION` alone also covers operations naming no atom, which the immediate role tells apart.
fn names_binding(op: Op) -> bool {
    op.traits().has(Traits::NAME_OPERATION) && op.immediate_role() == ImmediateRole::AtomIndex
}

/// Forgets `function`'s own name binding slot (`Function::self_binding_slot`) when nothing
/// can read it: its body reads the name as `LoadCallee`, no instruction or handler names the
/// slot, no closure's environment can hold it, and no direct eval or `with` resolves names
/// through the frame. Its activation then has no slot to fill with the callee, and a body
/// that addresses no other local runs without a frame (`CallPlan::registers_only`), as
/// Node's `Buffer.from` (`function from(value, ...)`) and Zod's `parse: function _parse()`.
pub(super) fn drop_unread_self_binding<'a>(
    function: &mut Function,
    superinstructions: &[Superinstruction],
    atom_name: impl Fn(usize) -> Option<&'a str>,
) {
    let Some(slot) = function.self_binding_slot else {
        return;
    };
    if function.kind.is_generator()
        || function.kind.is_async()
        || !function.plain_local_context_is_safe()
        || function.contains_with_statement(|atom| atom_name(atom) == Some(WITH_ENTER_BINDING))
    {
        return;
    }
    let captured = match &function.selective_capture_slots {
        Some(captured) => captured.binary_search(&slot).is_ok(),
        // Without a selective layout a closure or environment access may reach any slot.
        None => function
            .instructions()
            .any(|instruction| instruction.op().traits().has(ENVIRONMENT_REACHING)),
    };
    if !captured && !slot_is_named(function, superinstructions, slot) {
        function.self_binding_slot = None;
    }
}

/// Whether the code names `slot` outside a closure or environment: an instruction or
/// superinstruction member addresses it, a handler or eval binding site names it, or a clone
/// plan mentions it.
fn slot_is_named(function: &Function, superinstructions: &[Superinstruction], slot: u16) -> bool {
    function.instructions().any(|instruction| {
        if let Some(index) = instruction.immediate_as(ImmediateRole::SuperinstructionIndex) {
            return superinstructions[index as usize]
                .wide
                .iter()
                .any(|member| member.addressed_local_slots().any(|addressed| addressed == slot));
        }
        instruction.addressed_local_slots().any(|addressed| addressed == slot)
    }) || function.handlers.iter().any(|handler| {
        matches!(handler.slot, Some(ThrownValueSlot::Local(local)) if local == slot) || handler.return_slot == Some(slot)
    }) || function.environment_clones.mentions(slot)
        || function.binding_sites.iter().any(|site| {
            site.bindings.iter().any(|binding| matches!(binding.location, EvalBindingLocation::Local(local) if local == slot))
        })
}

/// Drops from `eligible` the slots the code names outside its instructions: parameters, the
/// `arguments` and self bindings, handler return slots, eval binding sites and clone plans.
fn exclude_named_slots(
    function: &Function,
    superinstructions: &[Superinstruction],
    eligible: &mut crate::bitset::BitSet,
) {
    // Parameters arrive in their slots, and these slots are named outside the code: the
    // `arguments` and self bindings, eval binding sites, handlers' return completion slots
    // and the environment clone plans a `CloneEnv` still runs (capture layout drops
    // unobservable clones, leaving their plans unreferenced). A handler's thrown value
    // follows its slot into a register (`ThrownValueSlot::Register`).
    let parameters = usize::from(function.params).min(eligible.len());
    (0..parameters).for_each(|slot| eligible.remove(slot));
    let cloned = environment_clone_indices(function, superinstructions);
    let named = function
        .arguments_slot
        .into_iter()
        .chain(function.self_binding_slot)
        .chain(
            function
                .handlers
                .iter()
                .filter_map(|handler| handler.return_slot),
        )
        .chain(function.environment_clones.named_slots(cloned.into_iter()))
        .chain(eval_binding_slots(function));
    for slot in named {
        eligible.remove(usize::from(slot));
    }
}

/// The environment clone indices of `function`'s code, its superinstructions' bodies included.
fn environment_clone_indices<'a>(
    function: &'a Function,
    superinstructions: &'a [Superinstruction],
) -> impl Iterator<Item = usize> + 'a {
    function
        .instructions()
        .chain(
            function
                .instructions()
                .filter_map(|instruction| {
                    instruction.immediate_as(ImmediateRole::SuperinstructionIndex)
                })
                .flat_map(|index| superinstructions[index as usize].wide.iter().copied()),
        )
        .filter(|instruction| instruction.op().traits().has(Traits::ENVIRONMENT_CLONE))
        .map(|instruction| instruction.environment_clone_index())
}

/// The local slots that eval binding sites name, which no parameter or capture is.
fn eval_binding_slots(function: &Function) -> impl Iterator<Item = u16> + '_ {
    function.binding_sites.iter().flat_map(|site| {
        site.bindings
            .iter()
            .filter_map(|binding| match binding.location {
                EvalBindingLocation::Local(slot) => Some(slot),
                EvalBindingLocation::Capture { .. } => None,
            })
    })
}

/// `plain_slots` are `function`'s plain local slots (`Function::plain_local_slots`);
/// `undefined_constant` is the program's constant index of `undefined`.
pub(super) fn promote<'a>(
    function: &mut Function,
    mut eligible: crate::bitset::BitSet,
    superinstructions: &[Superinstruction],
    undefined_constant: u32,
    atom_name: impl Fn(usize) -> Option<&'a str>,
    flow: &initialization::FlowCell,
    scratch: &mut CompileScratch,
) {
    // A by-name read inside `with` resolves a local through its frame slot.
    if eligible.is_empty()
        || function.contains_with_statement(|atom| atom_name(atom) == Some(WITH_ENTER_BINDING))
    {
        return;
    }
    exclude_arguments_local(function, &atom_name, &mut eligible);
    exclude_named_slots(function, superinstructions, &mut eligible);
    exclude_unpromotable_slots(function, superinstructions, &mut eligible, scratch);
    let mut registers = std::mem::take(&mut scratch.registers);
    let next = number_promoted_slots(function, &eligible, scratch, &mut registers);
    if next == function.registers {
        scratch.registers = registers;
        return;
    }
    function.registers = next;
    rewrite_promoted_frame(
        function,
        superinstructions,
        &registers,
        undefined_constant,
        flow,
        scratch,
    );
    scratch.registers = registers;
}

/// Drops from `eligible` the slot of a local named `arguments`: legacy `f.arguments` reflection
/// decides from its accesses (`Function::reflects_live_parameters`), which keep their slot.
fn exclude_arguments_local<'a>(
    function: &Function,
    atom_name: &impl Fn(usize) -> Option<&'a str>,
    eligible: &mut crate::bitset::BitSet,
) {
    for (slot, atom) in function.local_atoms.iter().enumerate() {
        if atom_name(atom.index()) == Some(ARGUMENTS) {
            eligible.remove(slot);
        }
    }
}

/// Drops from `eligible` the slots that by-name accesses resolve (`names_binding`) and the slots
/// of accesses no register can keep (`promotable_local_access`).
fn exclude_unpromotable_slots(
    function: &Function,
    superinstructions: &[Superinstruction],
    eligible: &mut crate::bitset::BitSet,
    scratch: &mut CompileScratch,
) {
    let mut exclude = |slot: usize| eligible.remove(slot);
    // The atoms by-name accesses resolve; a local of one of them keeps its slot.
    let mut by_name = std::mem::take(&mut scratch.by_name);
    by_name.clear();
    for instruction in function.instructions() {
        if let Some(index) = instruction.immediate_as(ImmediateRole::SuperinstructionIndex) {
            for member in superinstructions[index as usize].wide {
                member
                    .addressed_local_slots()
                    .for_each(|slot| exclude(usize::from(slot)));
            }
            continue;
        }
        if names_binding(instruction.op()) {
            by_name.push(instruction.atom_index());
        }
        if let Some(target) = instruction.numeric_local_target() {
            exclude(target.index());
        }
        if let Some(slot) = instruction
            .immediate_as(ImmediateRole::LocalSlot)
            .filter(|_| !promotable_local_access(instruction))
        {
            exclude(slot as usize);
        }
    }
    exclude_resolved_locals(function, &mut by_name, eligible);
    scratch.by_name = by_name;
}

/// Drops from `eligible` the slots of the locals whose atoms `by_name` holds: by-name accesses
/// resolve them.
fn exclude_resolved_locals(
    function: &Function,
    by_name: &mut Vec<u32>,
    eligible: &mut crate::bitset::BitSet,
) {
    by_name.sort_unstable();
    by_name.dedup();
    function
        .local_atoms
        .iter()
        .enumerate()
        .filter(|(_, local)| by_name.binary_search(local).is_ok())
        .for_each(|(slot, _)| eligible.remove(slot));
}

/// Whether the local access `instruction` may move its slot into a register: a dead-zone opening,
/// or a plain load or store, whose effects a register keeps.
fn promotable_local_access(instruction: WideInstruction) -> bool {
    let op = instruction.op();
    if op.traits().has(Traits::TDZ_INITIALIZE) {
        true
    // The move keeps the load's result flags.
    } else if op.traits().has(Traits::PLAIN_LOCAL_LOAD) {
        instruction.numeric_local_target().is_none()
            && instruction.numeric_local_store_target().is_none()
            && WideInstruction::new(
                REGISTER_MOVE,
                Register::from_raw(instruction.a()),
                Register::from_raw(0),
                Register::from_raw(0),
                0,
            )
            .result_flags_valid()
    } else {
        op.traits().has(Traits::PLAIN_LOCAL_STORE)
    }
}

/// Gives each slot of `eligible` that the code accesses a register, numbered from the function's
/// registers on, into `registers`, and returns the function's new register count. New registers
/// follow the existing ones while liveness still covers the function and operands can name them.
/// A function whose registers already outnumber what liveness covers has no root map to keep
/// (`ROOT_MAP_REGISTERS`), so only the operand domain bounds it: React SSR's `pushStartInstance`
/// (188 registers) keeps its switch and iteration slots in registers and runs without a frame.
fn number_promoted_slots(
    function: &Function,
    eligible: &crate::bitset::BitSet,
    scratch: &mut CompileScratch,
    registers: &mut Vec<Option<Register>>,
) -> Register {
    let uncovered = function.registers >= ROOT_MAP_REGISTERS;
    // A slot no instruction or handler names (a local compilation already promoted) needs no
    // register: nothing reads or writes it, and each register costs every activation a fill.
    let mut accessed = std::mem::take(&mut scratch.accessed);
    accessed.reset(eligible.len());
    mark_accessed_slots(function, &mut accessed);
    let mut next = function.registers;
    registers.clear();
    registers.resize(eligible.len(), None);
    for (slot, register) in registers.iter_mut().enumerate() {
        if eligible.contains(slot) && accessed.contains(slot) && register_fits(next, uncovered) {
            *register = Some(next);
            next += 1;
        }
    }
    scratch.accessed = accessed;
    next
}

/// Marks in `accessed` the local slots that `function`'s instructions and handlers name.
fn mark_accessed_slots(function: &Function, accessed: &mut crate::bitset::BitSet) {
    let mut access = |slot: usize| {
        accessed.checked_insert(slot);
    };
    for instruction in function.instructions() {
        instruction
            .addressed_local_slots()
            .for_each(|slot| access(usize::from(slot)));
    }
    for handler in &function.handlers {
        if let Some(ThrownValueSlot::Local(slot)) = handler.slot {
            access(usize::from(slot));
        }
    }
}

/// Whether a promoted slot may take the register `next`: past the root map's width only when
/// `uncovered`, and always within what an operand can name.
fn register_fits(next: Register, uncovered: bool) -> bool {
    (uncovered || next < ROOT_MAP_REGISTERS)
        && next <= Operand::PAYLOAD_MASK
        && next <= REGISTER_MASK
}

/// Rewrites `function`'s code with its promoted slots in `registers`: the entry loads of
/// `undefined`, each access as a register access, and the handlers' thrown values.
fn rewrite_promoted_frame(
    function: &mut Function,
    superinstructions: &[Superinstruction],
    registers: &[Option<Register>],
    undefined_constant: u32,
    flow: &initialization::FlowCell,
    scratch: &mut CompileScratch,
) {
    let written_first = written_before_reads(function, superinstructions, registers, flow);
    // The code is moved out, not copied: nothing below reads `function.code` before it is set back.
    let old = std::mem::take(&mut function.code);
    let mut code = scratch.code_buffer(old.len());
    push_entry_loads(
        &mut code,
        &mut function.wide,
        registers,
        &written_first,
        undefined_constant,
    );
    let register = |slot: usize| registers.get(slot).copied().flatten();
    let map = scratch.remap(old.len());
    rewrite_instructions(function, &old, &register, &mut code, map);
    map[old.len()] = code.len();
    relocate_promoted(function, &mut code, map, &old, &register);
    function.code = code;
    scratch.recycle_code(old);
}

/// Rewrites each instruction of `old` into `code` (`rewrite_promoted`), noting in `map` where the
/// instruction at each old pc begins.
fn rewrite_instructions(
    function: &mut Function,
    old: &[Instr],
    register: &impl Fn(usize) -> Option<Register>,
    code: &mut Vec<Instr>,
    map: &mut [usize],
) {
    for (pc, &packed) in old.iter().enumerate() {
        map[pc] = code.len();
        match rewrite_promoted(function.widened(packed), register, code, &mut function.wide) {
            Rewritten::Dropped => {}
            Rewritten::Kept => code.push(packed),
            Rewritten::Changed(instruction) => {
                code.push(encode(instruction, packed, &mut function.wide));
            }
        }
    }
}

/// Relocates `function`'s jumps, handlers and positions over its rewritten `code` (`map` moves
/// each old pc), and points its handlers' thrown values at the registers their slots took.
fn relocate_promoted(
    function: &mut Function,
    code: &mut [Instr],
    map: &[usize],
    old: &[Instr],
    register: &impl Fn(usize) -> Option<Register>,
) {
    relocate(
        code,
        &mut function.wide,
        map,
        &mut function.handlers,
        &mut function.parameter_end_pc,
        &mut function.binding_sites,
        &mut function.source_positions,
        old,
    );
    retarget_handler_slots(&mut function.handlers, register);
}

/// The promoted slots a read can reach before any store (`prepare_registers_for`). A frame slot
/// starts undefined, a register only once written, so these need an `undefined` on entry. Computed
/// before the code is moved out, since the analysis reads it.
fn written_before_reads(
    function: &Function,
    superinstructions: &[Superinstruction],
    registers: &[Option<Register>],
    flow: &initialization::FlowCell,
) -> crate::bitset::BitSet {
    let promoted =
        crate::bitset::BitSet::from_fn(registers.len(), |slot| registers[slot].is_some());
    initialization::initialized_before_reads(
        function,
        superinstructions,
        &promoted,
        &promoted,
        flow,
    )
}

/// Loads `undefined` into each promoted register not in `written_first`, at the entry of `code`.
fn push_entry_loads(
    code: &mut Vec<Instr>,
    wide: &mut Vec<WideInstruction>,
    registers: &[Option<Register>],
    written_first: &crate::bitset::BitSet,
    undefined_constant: u32,
) {
    for (slot, target) in registers.iter().enumerate() {
        if let Some(target) = *target
            && !written_first.contains(slot)
        {
            let load = WideInstruction::new(
                LOAD_CONST_OP,
                target,
                Register::from_raw(0),
                Register::from_raw(0),
                undefined_constant,
            );
            code.push(encode(
                load,
                Instr::new(
                    NOP,
                    Register::from_raw(0),
                    Register::from_raw(0),
                    Register::from_raw(0),
                    0,
                ),
                wide,
            ));
        }
    }
}

/// Points the handlers' thrown values at the registers their slots took.
fn retarget_handler_slots(
    handlers: &mut crate::heap::ThinBoxSlice<crate::bytecode::Handler>,
    register: &impl Fn(usize) -> Option<Register>,
) {
    for handler in handlers.iter_mut() {
        if let Some(ThrownValueSlot::Local(slot)) = handler.slot
            && let Some(target) = register(usize::from(slot))
        {
            handler.slot = Some(ThrownValueSlot::Register(target));
        }
    }
}

/// `instruction` in the slot `packed` held: packed when it fits, else in the wide table,
/// reusing `packed`'s entry when it was wide.
fn encode(instruction: WideInstruction, packed: Instr, wide: &mut Vec<WideInstruction>) -> Instr {
    if packed.is_wide() {
        *crate::bytecode::wide_entry_mut(wide, packed) = instruction;
        return packed;
    }
    Instr::try_new(
        instruction.op(),
        Register::from_raw(instruction.a()),
        Register::from_raw(instruction.b()),
        Register::from_raw(instruction.c()),
        instruction.imm(),
    )
    .unwrap_or_else(|| {
        wide.push(instruction);
        Instr::wide(wide.len() - 1).expect("wide table index fits the packed domain")
    })
}

#[path = "frame_registers/instructions.rs"]
mod instructions;
use instructions::{Rewritten, rewrite_promoted};

#[cfg(test)]
#[path = "frame_registers/role_tests.rs"]
mod role_tests;
