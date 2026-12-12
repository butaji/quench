//! A default an object literal defines and a callee overwrites before anything reads it is a dead store: its value
//! joins no field and is written nowhere (`Bodies::overwrites`). The solve proves it at a call (`observe`): the
//! argument is a literal of this function that nothing held between its definition and the call, and the callee,
//! reading no `arguments`, stores the field to that parameter in the straight-line code its entry runs before anything
//! else reads the parameter or makes a call. The literal's object is then held by nothing else until those stores, so
//! each field they store holds the stored value before any read of it (`Object.extend(defaults, options)` after
//! `enumerate` unrolls its `for-in`). The driver solves again with the proof and checks the new solve proves it again.
use super::kinds::{Context, Val};
use quench_runtime::bytecode::{Register, WideInstruction, for_each_instruction_successor, unfold};
use quench_runtime::staged::meaning_facts::field_store_registers;
use quench_runtime::staged::meaning_residual::{makes_call, reads_register};
use std::cell::RefCell;

/// The fields of object literal `site` (`ResidualProgram::object_site_atoms`) in `function` a callee overwrites before
/// any read. A program function and a literal site name it across the rewrites that move pcs (`unroll`, `unfold`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Overwritten {
    pub(super) function: u32,
    pub(super) site: u32,
    pub(super) atoms: Vec<u32>,
}

thread_local! {
    /// The overwrites a solve proved since the driver last took them (`take`).
    static REQUESTED: RefCell<Vec<Overwritten>> = const { RefCell::new(Vec::new()) };
}

/// The overwrites solves proved since the last take.
pub(super) fn take() -> Vec<Overwritten> {
    REQUESTED.with(|requested| std::mem::take(&mut *requested.borrow_mut()))
}

/// Notes each literal argument of the call at `pc` of `callee` whose fields the callee overwrites first.
pub(super) fn observe(
    cx: &Context<'_>,
    pc: usize,
    state: &[Val],
    instruction: WideInstruction,
    callee: u32,
) {
    let caller = cx.bodies.code(cx.function);
    let stable = (cx.function as usize) < cx.program.function_count()
        && cx
            .program
            .function(cx.function as usize)
            .handlers
            .is_empty()
        && !cx.bodies.reads_arguments(callee);
    if !stable {
        return;
    }
    let window = instruction.call_window();
    let homes = unfold::parameter_homes(cx.program.function(cx.bodies.origin(callee)));
    for (argument, home) in homes
        .into_iter()
        .filter(|(argument, _)| *argument < window.count)
    {
        let register = window.base + argument;
        if let Some(overwritten) = overwrites(
            cx,
            (caller, pc),
            state,
            (register, cx.bodies.code(callee), home),
        ) {
            REQUESTED.with(|requested| requested.borrow_mut().push(overwritten));
        }
    }
}

/// The fields of the literal argument in `register` of the call at `pc` of `caller` that the callee's `code` stores to
/// the parameter in `home` first; `None` where the argument is no fresh literal of the caller, or none is.
fn overwrites(
    cx: &Context<'_>,
    (caller, pc): (&[WideInstruction], usize),
    state: &[Val],
    (register, code, home): (Register, &[WideInstruction], Register),
) -> Option<Overwritten> {
    let Some(Val::Object(class)) = state.get(usize::from(register)) else {
        return None;
    };
    let (function, at) = cx.bodies.literal_site(*class)?;
    let (site, keys) = literal_keys(cx, caller, at as usize, register)?;
    let fresh = function == cx.function && held_by_none(caller, (at as usize, pc), register);
    let atoms: Vec<u32> = entry_stores(code, home)
        .into_iter()
        .filter(|atom| keys.contains(atom))
        .collect();
    (fresh && !atoms.is_empty()).then_some(Overwritten {
        function,
        site,
        atoms,
    })
}

/// The site and keys of the object literal at `at` of `code` that defines `register`.
fn literal_keys(
    cx: &Context<'_>,
    code: &[WideInstruction],
    at: usize,
    register: Register,
) -> Option<(u32, Vec<u32>)> {
    let literal = *code.get(at)?;
    let (site, _) = super::heap::object_literal(literal)?;
    let keys = cx.program.object_site_atoms(site)?.to_vec();
    (literal.result_register() == register).then_some((u32::try_from(site).ok()?, keys))
}

/// Whether every path from the literal at `literal` reaches the call at `call` through code that calls nothing and
/// neither reads nor writes `register`.
fn held_by_none(
    code: &[WideInstruction],
    (literal, call): (usize, usize),
    register: Register,
) -> bool {
    (literal + 1..call).all(|pc| {
        let instruction = code[pc];
        let mut within = true;
        for_each_instruction_successor(pc, instruction, |target| {
            within &= (literal + 1..=call).contains(&target)
        });
        within
            && !makes_call(instruction)
            && !reads_register(instruction, register)
            && !writes(instruction, register)
    }) && literal < call
}

/// The fields the straight-line code `code` runs from its entry stores to the object in `home` before it reads the
/// register otherwise, writes it, makes a call or branches.
fn entry_stores(code: &[WideInstruction], home: Register) -> Vec<u32> {
    let mut atoms = Vec::new();
    for (pc, instruction) in code.iter().enumerate() {
        let stores = field_store_registers(*instruction)
            .is_some_and(|(value, base)| base == home && value != home);
        if stores {
            atoms.push(instruction.atom_index());
            continue;
        }
        let mut straight = true;
        for_each_instruction_successor(pc, *instruction, |target| straight &= target == pc + 1);
        if !straight
            || makes_call(*instruction)
            || reads_register(*instruction, home)
            || writes(*instruction, home)
        {
            break;
        }
    }
    atoms
}

/// Whether `instruction` writes `register`.
fn writes(instruction: WideInstruction, register: Register) -> bool {
    instruction
        .written_registers()
        .any(|written| written == register)
}
