//! A `split` of a constant string by a constant separator folds to its pieces before the solve: the build holds both
//! operands, and `String.prototype` is an intrinsic the closed program never writes (`ops`), so the call's result is the
//! array literal of the pieces (`MakeConstArray`). The compiler's sequence `LoadConst s; GetField f = s.split;
//! LoadConst a; Call f(s, a)` becomes the array's load, the method read the load of the receiver into `f` (whose value
//! no path past the call reads before it writes it again).
use quench_runtime::bitset::BitSet;
use quench_runtime::bytecode::unfold::{constant_array, constant_load};
use quench_runtime::bytecode::{
    Constant, FieldLookup, Register, ResidualProgram, WideInstruction,
    for_each_instruction_successor,
};
use quench_runtime::compile::liveness::{RegisterSet, register_in, transfer};
use quench_runtime::staged::meaning::performed;
use quench_runtime::staged::meaning_facts::{loaded_constant_index, read_field_lookup};
use quench_runtime::staged::meaning_residual::is_call_opcode;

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
    if !shaped([receiver, method, separator], call)
        || !named_split(program, method)
        || !dead_after(program, code, pc, method.result_register())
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
    is_call_opcode(call)
        && loaded_constant_index(receiver).is_some()
        && method_base(method) == Some(receiver.result_register())
        && loaded_constant_index(separator).is_some()
        && call.register_b() == method.result_register()
        && call.register_c() == receiver.result_register()
        && {
            let window = call.call_window();
            (window.base, window.count) == (separator.result_register(), SEPARATOR_ONLY)
        }
}

/// The lookup `method` names, where it is a named read (`GetField`).
fn method_lookup(method: WideInstruction) -> Option<FieldLookup> {
    read_field_lookup(performed(method).as_ref())
}

/// The register the field read `method` reads its base from (`None` for `this`, a local or a site's base).
fn method_base(method: WideInstruction) -> Option<quench_runtime::bytecode::Register> {
    match method_lookup(method)? {
        quench_runtime::bytecode::FieldLookup::Atom { base, .. } => base.register_index(),
        quench_runtime::bytecode::FieldLookup::Site(_) => None,
    }
}

/// Whether the field read `method` names `split` by its atom; a read through a field site folds nothing.
fn named_split(program: &ResidualProgram, method: WideInstruction) -> bool {
    matches!(method_lookup(method), Some(FieldLookup::Atom { atom, .. })
        if program.atoms.get(atom as usize).is_some_and(|name| name == SPLIT))
}

/// The String constant `load` loads.
fn text(program: &ResidualProgram, load: WideInstruction) -> Option<String> {
    match program.constants.get(loaded_constant_index(load)?)? {
        Constant::String(text) => Some(text.to_string()),
        _ => None,
    }
}

/// Whether every path from `pc` writes `slot` before reading it.
pub(in crate::aot::residual) fn dead_at(
    program: &ResidualProgram,
    code: &[WideInstruction],
    pc: usize,
    slot: Register,
) -> bool {
    pc.checked_sub(1)
        .is_some_and(|before| dead_after(program, code, before, slot))
}

/// Whether every path past `pc` writes `register` before it reads it (or ends), each instruction's reads and writes as
/// the compiler's liveness has them (`liveness::transfer`: a call's argument window included). A register past the
/// masks' width may be read.
pub(super) fn dead_after(
    program: &ResidualProgram,
    code: &[WideInstruction],
    pc: usize,
    register: Register,
) -> bool {
    let index = usize::from(register);
    if index >= RegisterSet::BITS as usize {
        return false;
    }
    let mut seen = BitSet::new(code.len());
    let mut work = vec![pc + 1];
    while let Some(at) = work.pop() {
        let Some(instruction) = code.get(at).copied() else {
            continue;
        };
        if !seen.insert(at) {
            continue;
        }
        let (uses, definitions) = transfer(
            instruction,
            program,
            &program.field_sites,
            &program.superinstructions,
        );
        if register_in(uses, index) {
            return false;
        }
        if !register_in(definitions, index) {
            for_each_instruction_successor(at, instruction, |target| work.push(target));
        }
    }
    true
}
