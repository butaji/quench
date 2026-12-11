//! Which of each function's parameters and `this` it confines: no holder of the value it is passed lets it reach
//! anything but the function's own frame (`frame_objects::confines` from the parameter's home, or from each `LoadThis`).
//! A call passing a value to a confined position keeps it to the caller's frame, since the callee's frame lies within
//! it: a construction's object may then live in the caller's frame across the call (argument escape: Choi, Gupta,
//! Serrano, Sreedhar, Midkiff, "Escape analysis for Java", OOPSLA 1999).
//!
//! The summaries are the greatest fixpoint over the call graph: every position starts confined and loses that where its
//! walk lets the value out, through a call too, until no position changes. A recursive call that only passes the value
//! on stays confined, which holds, since no call along the cycle lets it out.
use super::frame_objects::{Origin, confines};
use super::kinds::{Analysis, Val};
use quench_runtime::ResidualProgram;
use quench_runtime::bitset::BitSet;
use quench_runtime::bytecode::{ImmediateLayout, Register, Traits, WideInstruction, unfold};
use quench_runtime::staged::meaning;
use quench_runtime::staged::meaning_residual::is_make_closure_opcode;

/// The position of `this` in a summary; parameter `n` is at `n + 1`.
const THIS: usize = 0;

/// Per function, the positions it confines (`THIS`, then each parameter).
pub(super) fn confined(program: &ResidualProgram, analysis: &Analysis) -> Vec<BitSet> {
    let mut confined: Vec<BitSet> = (0..analysis.bodies.count() as u32)
        .map(|function| initial(program, analysis, function))
        .collect();
    while narrowed(program, analysis, &mut confined) {}
    confined
}

/// Every position of a reached function that catches nothing and never reads `arguments` (whose object would hold its
/// parameters), as the fixpoint's start; none of any other.
fn initial(program: &ResidualProgram, analysis: &Analysis, function: u32) -> BitSet {
    let origin = program.function(analysis.bodies.origin(function));
    let walkable = analysis.functions[function as usize].is_some()
        && origin.handlers.is_empty()
        && !analysis.bodies.reads_arguments(function);
    let positions = usize::from(origin.params) + 1;
    BitSet::from_fn(positions, |_| walkable)
}

/// Removes each position whose walk lets its value out under `confined`: whether any was removed.
fn narrowed(program: &ResidualProgram, analysis: &Analysis, confined: &mut [BitSet]) -> bool {
    let mut changed = false;
    for function in 0..confined.len() {
        let positions: Vec<usize> = confined[function].iter().collect();
        for position in positions {
            if !position_confined(program, (analysis, confined), function as u32, position) {
                confined[function].remove(position);
                changed = true;
            }
        }
    }
    changed
}

/// Whether `function` confines the value at `position` under the summaries `confined`.
fn position_confined(
    program: &ResidualProgram,
    (analysis, confined): (&Analysis, &[BitSet]),
    function: u32,
    position: usize,
) -> bool {
    let code = analysis.bodies.code(function);
    let origin = match position {
        THIS if code.iter().copied().any(reads_this_implicitly) => return false,
        THIS => Origin::This,
        parameter => {
            let homes = unfold::parameter_homes(program.function(analysis.bodies.origin(function)));
            match homes
                .iter()
                .find(|(argument, _)| usize::from(*argument) + 1 == parameter)
            {
                Some((_, home)) => Origin::Parameter(*home),
                // A parameter no register holds is never read.
                None => return true,
            }
        }
    };
    confines(code, origin, &|pc, instruction, fresh| {
        call_confines((analysis, confined), (function, pc), instruction, fresh)
    })
}

/// Whether the call `instruction` at `pc` of `caller` keeps each holder of `fresh` it reads to the caller's frame: it
/// names closures (`Val::Closure`, `Val::Closures`) whose bodies each confine every position a holder takes, and no
/// holder is the callee.
pub(super) fn call_confines(
    (analysis, confined): (&Analysis, &[BitSet]),
    (caller, pc): (u32, usize),
    instruction: WideInstruction,
    fresh: &[Register],
) -> bool {
    if !meaning::is_call(instruction) || fresh.contains(&instruction.register_b()) {
        return false;
    }
    let Some(Some(kinds)) = analysis.functions.get(caller as usize) else {
        return false;
    };
    // A closure, or a set of them (a polymorphic call): each body that may run confines what it is passed. A bound
    // closure shifts its arguments past the bound ones, so it confines nothing here.
    let callees = match kinds.states.slot(pc, usize::from(instruction.register_b())) {
        Some(kind @ (Val::Closure(_) | Val::Closures(..))) => kind.closures(),
        _ => None,
    };
    let Some((callees, _)) = callees.filter(|(callees, _)| !callees.is_empty()) else {
        return false;
    };
    let bodies: Vec<u32> = callees
        .iter()
        .map(|callee| analysis.bodies.callee(caller, pc, *callee))
        .collect();
    let confines_at = |position: usize| {
        bodies.iter().all(|body| {
            confined
                .get(*body as usize)
                .is_some_and(|positions| positions.contains(position))
        })
    };
    let window = ImmediateLayout::call_window_base(instruction.imm());
    let count = ImmediateLayout::argument_count(instruction.imm());
    let passed = |register: Register| {
        let receiver = register == instruction.register_c();
        let argument = (register >= window && register - window < count)
            .then(|| usize::from(register - window) + 1);
        (receiver || argument.is_some())
            && (!receiver || confines_at(THIS))
            && argument.is_none_or(confines_at)
    };
    fresh
        .iter()
        .all(|holder| !reads(instruction, *holder) || passed(*holder))
}

/// Whether `instruction` reads `this` through no register the walk follows, other than to store a named field of it: a
/// call on `this` (`CallThisMethod`), or a closure that may capture it (an arrow's lexical `this`).
fn reads_this_implicitly(instruction: WideInstruction) -> bool {
    let traits = instruction.op().traits();
    traits.has(Traits::THIS_RECEIVER) && !traits.has(Traits::THIS_FIELD_STORE)
        || is_make_closure_opcode(instruction)
}

/// Whether `instruction` reads `register`.
fn reads(instruction: WideInstruction, register: Register) -> bool {
    unfold::read_registers(instruction).is_ok_and(|reads| reads.contains(&register))
}
