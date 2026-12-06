//! A `split` of a constant string by a constant separator folds to its pieces before the solve: the build holds both
//! operands, and `String.prototype` is an intrinsic the closed program never writes (`ops`), so the call's result is the
//! array literal of the pieces (`MakeConstArray`). The compiler's sequence `LoadConst s; GetField f = s.split;
//! LoadConst a; Call f(s, a)` becomes the array's load, the method read the load of the receiver into `f` (whose value
//! no path past the call reads before it writes it again).
use quench_runtime::bitset::BitSet;
use quench_runtime::bytecode::unfold::{constant_array, constant_load};
use quench_runtime::bytecode::{
    Constant, FieldLookup, ImmediateRole, Register, ResidualProgram, WideInstruction,
    for_each_instruction_successor,
};
use quench_runtime::staged::meaning_residual::{
    is_call_opcode, is_get_field_opcode, is_load_const_opcode, reads_register,
};

/// The method name the fold reads.
const SPLIT: &str = "split";

/// The instructions before the call the fold reads: the receiver's load, the method read, the separator's load.
const PRELUDE: usize = 3;

/// The method read's place in the prelude.
const METHOD: usize = 1;

/// The arguments `split` takes here: the separator alone.
const SEPARATOR_ONLY: u16 = 1;

/// `code` with each `split` of constants folded; `None` where none folds.
pub(super) fn folded(
    program: &mut ResidualProgram,
    code: &[WideInstruction],
) -> Option<Vec<WideInstruction>> {
    let mut folded = code.to_vec();
    let mut any = false;
    for pc in 0..code.len() {
        if let Some((at, method, array)) = fold(program, code, pc) {
            (folded[at], folded[pc]) = (method, array);
            any = true;
        }
    }
    any.then_some(folded)
}

/// The method read's pc and replacement, and the call's, where `code[pc]` calls `split` of constants.
fn fold(
    program: &mut ResidualProgram,
    code: &[WideInstruction],
    pc: usize,
) -> Option<(usize, WideInstruction, WideInstruction)> {
    let start = pc.checked_sub(PRELUDE)?;
    let [receiver, method, separator] =
        <[WideInstruction; PRELUDE]>::try_from(code.get(start..pc)?).ok()?;
    let call = *code.get(pc)?;
    let named = method_atom(method, receiver)
        .and_then(|atom| program.atoms.get(atom as usize))
        .is_some_and(|name| name == SPLIT);
    if !shaped([receiver, method, separator], call)
        || !named
        || entered_within(code, start + 1..=pc)
        || !dead_after(code, pc, method.result_register())
    {
        return None;
    }
    let pieces: Vec<String> = text(program, receiver)?
        .split(text(program, separator)?.as_str())
        .map(str::to_string)
        .collect();
    let separated = !text(program, separator)?.is_empty();
    let constant = separated
        .then(|| program.string_run(&pieces.iter().map(String::as_str).collect::<Vec<_>>()))??;
    let count = u16::try_from(pieces.len()).ok()?;
    let array = constant_array(call.result_register(), count, constant);
    Some((
        start + METHOD,
        constant_load(method.result_register(), receiver.imm()),
        array,
    ))
}

/// Whether `call` calls the method `method` reads of the constant `receiver` loads, with the constant `separator`
/// loads its one argument.
fn shaped(
    [receiver, method, separator]: [WideInstruction; PRELUDE],
    call: WideInstruction,
) -> bool {
    let window = call.call_window();
    is_call_opcode(call)
        && is_load_const_opcode(receiver)
        && is_get_field_opcode(method)
        && is_load_const_opcode(separator)
        && plain_result(call)
        && call.register_b() == method.result_register()
        && call.register_c() == receiver.result_register()
        && (window.base, window.count) == (separator.result_register(), SEPARATOR_ONLY)
}

/// The atom `method` reads off the register `receiver` loads; `None` for a read through any other base.
fn method_atom(method: WideInstruction, receiver: WideInstruction) -> Option<u32> {
    match method.op().immediate_role() {
        ImmediateRole::FieldLookup => match method.field_lookup()? {
            FieldLookup::Atom { atom, base, .. }
                if base.register_index() == Some(receiver.result_register()) =>
            {
                Some(atom)
            }
            _ => None,
        },
        ImmediateRole::AtomIndex => {
            (method.register_b() == receiver.result_register()).then(|| method.atom_index())
        }
        _ => None,
    }
}

/// Whether `call` writes its result to a register alone: a call that also returns it or sets `this` with it carries
/// flags in its result field that the array load would drop.
fn plain_result(call: WideInstruction) -> bool {
    call.a() == call.result_register()
}

/// Whether a jump lands on a pc of `run`: the fold rewrites the run as one straight sequence.
fn entered_within(code: &[WideInstruction], run: core::ops::RangeInclusive<usize>) -> bool {
    code.iter().enumerate().any(|(at, instruction)| {
        let mut lands = false;
        for_each_instruction_successor(at, *instruction, |target| {
            lands |= target != at + 1 && run.contains(&target);
        });
        lands
    })
}

/// The String constant `load` loads.
fn text(program: &ResidualProgram, load: WideInstruction) -> Option<String> {
    match program.constants.get(load.imm() as usize)? {
        Constant::String(text) => Some(text.to_string()),
        _ => None,
    }
}

/// Whether every path past `pc` writes `register` before it reads it (or ends).
fn dead_after(code: &[WideInstruction], pc: usize, register: Register) -> bool {
    let mut seen = BitSet::new(code.len());
    let mut work = vec![pc + 1];
    while let Some(at) = work.pop() {
        let Some(instruction) = code.get(at).copied() else {
            continue;
        };
        if !seen.insert(at) || writes_first(instruction, register) {
            continue;
        }
        if reads_register(instruction, register) {
            return false;
        }
        for_each_instruction_successor(at, instruction, |target| work.push(target));
    }
    true
}

/// Whether `instruction` writes `register` without reading it.
fn writes_first(instruction: WideInstruction, register: Register) -> bool {
    !reads_register(instruction, register)
        && instruction
            .written_registers()
            .any(|written| written == register)
}
