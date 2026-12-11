//! Shared helpers: solve a source function from its staged rows and read what it returns.

#![allow(dead_code)]

use quench_runtime::bytecode::Constant;
use quench_runtime::staged::abstract_flow::Solved;
use quench_runtime::staged::abstract_frame::{AbstractFrame, Slot};
use quench_runtime::staged::abstract_program;
use quench_runtime::staged::abstract_stage::Abstract;
use quench_runtime::staged::{self, DecodeContext};
use quench_runtime::{Engine, ResidualProgram, Value};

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
fn solve(source: &str, entry: Option<&str>, name: &str) -> Solved {
    let program =
        Engine::specialize(source, "abstract.js").unwrap_or_else(|errors| panic!("{errors:?}"));
    let (start, index) = (
        entry.map_or(0, |entry| named(&program, entry)),
        named(&program, name),
    );
    let function = program.function(start);
    let mut entry = AbstractFrame::new(usize::from(function.registers), Slot::ANY);
    entry.slots.fill(Slot::ANY);
    let constant_at = |index: usize| {
        let value = match program.constants.get(index)? {
            Constant::Number(number) => Value::number(*number),
            Constant::Boolean(boolean) => Value::boolean(*boolean),
            Constant::Null => Value::NULL,
            Constant::Undefined => Value::UNDEFINED,
            _ => return None,
        };
        Some(staged::Constant::untyped(value))
    };
    let context = DecodeContext {
        constant_at: Some(&constant_at),
        ..DecodeContext::of(&program)
    };
    let mut stage = Abstract::default();
    let mut functions =
        abstract_program::solve(&mut stage, &program, context, (start as u32, entry));
    functions[index].take().expect("the function is solved")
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
