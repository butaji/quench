//! Shared helpers: solve a source function from its staged rows and read what it returns.

#![allow(dead_code)]

use quench_runtime::staged::abstract_flow::Solved;
use quench_runtime::staged::abstract_frame::{AbstractFrame, Slot};
use quench_runtime::staged::abstract_program;
use quench_runtime::staged::abstract_stage::Abstract;
use quench_runtime::staged::demand;
use quench_runtime::staged::program_set::ProgramSet;
use quench_runtime::staged::{self, DecodeContext};
use quench_runtime::{Engine, ResidualProgram};

/// The function of `program` named `name`.
pub fn named(program: &ResidualProgram, name: &str) -> usize {
    (0..program.functions.len())
        .find(|&index| {
            let atom = program.function(index).name;
            atom.and_then(|atom| program.atoms.get(atom as usize))
                .is_some_and(|text| text == name)
        })
        .unwrap_or_else(|| panic!("no function {name}"))
}

/// The solve of `source`'s function `name`, entered with any word in every register, with the
/// program's immediate constants (Numbers, Booleans, `null`, `undefined`) typed by their values.
pub fn solved(source: &str, name: &str) -> Solved {
    solve(source, Some(name), name)
}

/// The solve of `source`'s function `name` where the program runs from its script: the script's
/// own bindings and calls reach it.
pub fn solved_from_script(source: &str, name: &str) -> Solved {
    solve(source, None, name)
}

/// The solve of function `name`, the program entered at function `entry` (the script where none).
pub fn solve(source: &str, entry: Option<&str>, name: &str) -> Solved {
    solve_with_stage(source, entry, name).1
}

/// Preserve the fact table for tests that inspect the sites of a solved value.
pub fn solve_with_stage(source: &str, entry: Option<&str>, name: &str) -> (Abstract, Solved) {
    let (program, stage, mut functions) = solve_program(source, entry);
    let index = named(&program, name);
    (stage, functions[index].take().expect("the function is solved"))
}

/// The program of `source`, the fact table of its solve, and every function's solve, the program entered at function
/// `entry` (the script where none).
pub fn solve_program(source: &str, entry: Option<&str>) -> (ResidualProgram, Abstract, Vec<Option<Solved>>) {
    let program = compile(source);
    let start = entry.map_or(0, |entry| named(&program, entry));
    let function = program.function(start);
    let mut frame = AbstractFrame::new(usize::from(function.registers), Slot::ANY);
    frame.slots.fill(Slot::ANY);
    let constant_at = |index| staged::Constant::from_pool(&program, index);
    let context = DecodeContext {
        constant_at: Some(&constant_at),
        ..DecodeContext::of(&program)
    };
    let mut stage = Abstract::default();
    let mut functions =
        abstract_program::solve(&mut stage, &program, context, (start as u32, frame));
    demand::fold_all(&ProgramSet::single(&program, context), &mut functions);
    (program, stage, functions)
}

/// The residual program of `source`, compiled as a file of its own.
pub fn compile(source: &str) -> ResidualProgram {
    Engine::specialize(source, "abstract.js").unwrap_or_else(|errors| panic!("{errors:?}"))
}

/// `name` in `source` returns one word: an int32 or a binary64 as the number `expected`.
pub fn returns(source: &str, name: &str, expected: i32) {
    returns_number(solved(source, name), name, expected);
}

/// `solved` returns one word: an int32 or a binary64 as the number `expected`.
pub fn returns_number(solved: Solved, name: &str, expected: i32) {
    let returned = solved.returned;
    let word = returned.value.word.as_constant();
    let int = u64::from(expected as u32);
    let number = f64::from(expected).to_bits();
    assert!(
        word == Some(int) || word == Some(number),
        "{name} returns {returned:?}"
    );
}
