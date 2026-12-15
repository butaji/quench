//! Rest parameters read only by index and `length` keep no array: such a body's reads of the
//! rest register become `RestGet` and `RestLength`, which read the values its activation kept
//! past the fixed parameters (`Function::rest_view`). An entry that keeps those values leaves
//! the register `undefined` and makes no array; any other entry still makes the array, and
//! the reads then read it, so every entry stays exact. A spread of the whole rest parameter
//! (`f(...rest)`, a `Move` of it into the window of the `CallSpread` right after) becomes
//! `CallRest`, which spreads the kept values where the register holds `undefined`.
use super::liveness::{self, MethodArguments, RegisterSet, register_bit};
use crate::bitset::BitSet;
use crate::bytecode::{
    FieldLookup, FieldSite, Function, Instr, Op, Superinstruction, Traits, WideInstruction, the_op,
};

const REST_INDEX_READ_OP: Op = the_op(Traits::REST_INDEX_READ);
const REST_LENGTH_READ_OP: Op = the_op(Traits::REST_LENGTH_READ);
const REST_SPREAD_CALL_OP: Op = the_op(Traits::REST_SPREAD_CALL);

/// Rewrites `function`'s reads of its rest parameter where every use is `rest[key]` or
/// `rest.length` and no instruction writes it.
pub(super) fn rewrite(
    function: &mut Function,
    methods: &dyn MethodArguments,
    fields: &[FieldSite],
    supers: &[Superinstruction],
    is_length: &dyn Fn(u32) -> bool,
) {
    if !rest_candidate(function) {
        return;
    }
    let fixed = function.params - 1;
    let Some(rest) = function.promoted_register(fixed) else {
        return;
    };
    let Some(transfers) = liveness::transfers(function, methods, fields, supers) else {
        return;
    };
    let code: Vec<_> = function.instructions().collect();
    let entered = entered_pcs(&code);
    let Some(replacements) = rest_replacements(&code, &entered, &transfers, rest, fixed, is_length)
    else {
        return;
    };
    for (pc, replacement) in replacements {
        function.code[pc] = replacement;
    }
}

/// Whether a function's rest parameter may be read without its array: a plain body whose
/// arguments and dynamic scope are its own, and no class constructor.
fn rest_candidate(function: &Function) -> bool {
    function.rest
        && function.wide.is_empty()
        && !function.kind.is_async()
        && !function.kind.is_generator()
        && !function.has_dynamic_scope_access()
        && function.arguments_slot.is_none()
        && function.has_restricted_legacy_caller_access()
        && !function.kind.is_class_constructor()
        && !function.kind.derived()
}

/// The pcs of a body (and its end) that a jump enters other than from the pc before.
fn entered_pcs(code: &[WideInstruction]) -> BitSet {
    let mut entered = BitSet::new(code.len() + 1);
    for (pc, instruction) in code.iter().enumerate() {
        crate::bytecode::for_each_instruction_successor(pc, *instruction, |successor| {
            if successor != pc + 1 && successor < entered.len() {
                entered.insert(successor);
            }
        });
    }
    entered
}

/// The replacement of each instruction that reads the rest register, or None when one of them
/// cannot be replaced, which keeps the array for every entry.
fn rest_replacements(
    code: &[WideInstruction],
    entered: &BitSet,
    transfers: &[(RegisterSet, RegisterSet)],
    rest: Register,
    fixed: u16,
    is_length: &dyn Fn(u32) -> bool,
) -> Option<Vec<(usize, Instr)>> {
    let bit = register_bit(rest);
    let mut replacements = Vec::new();
    for (pc, instruction) in code.iter().copied().enumerate() {
        let (uses, definitions) = transfers[pc];
        if definitions & bit != 0 {
            return None;
        }
        if uses & bit == 0 {
            continue;
        }
        let element = is_element_read(instruction, rest);
        let field = !element && is_field_read(instruction);
        if !element && !field && is_register_copy_of(instruction, rest) {
            replacements.push(spread_replacement(code, entered, pc, rest)?);
            continue;
        }
        let replacement = if element {
            element_read_replacement(instruction, rest, fixed)
        } else if field {
            field_read_replacement(instruction, rest, fixed, is_length)
        } else {
            None
        };
        replacements.push((pc, replacement?));
    }
    Some(replacements)
}

/// `rest[key]` with a key that is not the rest register itself.
fn is_element_read(instruction: WideInstruction, rest: Register) -> bool {
    instruction.op().traits().has(Traits::ELEMENT_LOAD)
        && instruction.result_flags() == 0
        && Register::from_raw(instruction.b()) == rest
        && Register::from_raw(instruction.c()) != rest
}

fn element_read_replacement(
    instruction: WideInstruction,
    rest: Register,
    fixed: u16,
) -> Option<Instr> {
    Instr::try_new(
        REST_INDEX_READ_OP,
        instruction.result_register(),
        Register::from_raw(instruction.c()),
        rest,
        u32::from(fixed),
    )
}

/// A field read whose result is not flagged, which may be `rest.length`.
fn is_field_read(instruction: WideInstruction) -> bool {
    instruction.op().traits().has(Traits::FIELD_LEAF) && instruction.result_flags() == 0
}

fn field_read_replacement(
    instruction: WideInstruction,
    rest: Register,
    fixed: u16,
    is_length: &dyn Fn(u32) -> bool,
) -> Option<Instr> {
    match instruction.field_lookup() {
        Some(FieldLookup::Atom { atom, base, .. })
            if is_length(atom) && base.register_index() == Some(rest) =>
        {
            Instr::try_new(
                REST_LENGTH_READ_OP,
                instruction.result_register(),
                rest,
                Register::from_raw(0),
                u32::from(fixed),
            )
        }
        _ => None,
    }
}

/// A `Move window, rest`, which the window's one-value spread call takes over.
fn is_register_copy_of(instruction: WideInstruction, rest: Register) -> bool {
    instruction.op().traits().has(Traits::REGISTER_COPY)
        && instruction.result_flags() == 0
        && Register::from_raw(instruction.b()) == rest
}

/// The `CallRest` that replaces the spread call of the `Move` at `pc`: the call is the next
/// instruction that is not a no-op, and no jump enters the span between them.
fn spread_replacement(
    code: &[WideInstruction],
    entered: &BitSet,
    pc: usize,
    rest: Register,
) -> Option<(usize, Instr)> {
    let window = code[pc].result_register();
    let next = (pc + 1..code.len()).find(|&at| !code[at].op().traits().has(Traits::NO_OP))?;
    let call = code.get(next).copied().filter(|call| {
        call.op().traits().has(Traits::SPREAD_CALL)
            && !(pc + 1..=next).any(|at| entered.contains(at))
            && !call.direct_eval()
            && !call.parameter_eval()
            && call.call_window().base == window
            && call.call_window().count == 1
            && window != rest
            && Register::from_raw(call.b()) != rest
            && Register::from_raw(call.c()) != rest
    })?;
    let spread = Instr::try_new(
        REST_SPREAD_CALL_OP,
        Register::from_raw(call.a()),
        Register::from_raw(call.b()),
        Register::from_raw(call.c()),
        call.imm(),
    )?;
    Some((next, spread))
}
