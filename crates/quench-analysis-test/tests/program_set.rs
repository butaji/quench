//! A `ProgramSet` of files compiled apart (`staged::program_set`): each file's closures and object sites are
//! numbered globally, so the solve of one file's function over the set names that file's own ids.

mod common;

use common::{compile, named};
use quench_runtime::ResidualProgram;
use quench_runtime::staged::abstract_frame::{AbstractFrame, Slot};
use quench_runtime::staged::abstract_program::{closure, solve_set};
use quench_runtime::staged::abstract_stage::Abstract;
use quench_runtime::staged::program_set::ProgramSet;
use quench_runtime::staged::abstract_flow::Solved;
use quench_runtime::staged::{Allocation, DecodeContext};

/// The first file: a function returning a closure, and one returning an object literal.
const FIRST: &str = "function makeClosure() { return function () { return 1; }; } function makeObject() { return { a: 1 }; }";

/// The second file, of the same shape, with its own closure and literal.
const SECOND: &str = "function makeClosure() { return function () { return 2; }; } function makeObject() { return { b: 2 }; }";

/// The solve of global function `global` of `set` as the set's entry, with the solver's state after it.
fn solve_entry(set: &ProgramSet<'_>, global: u32) -> (Abstract, Solved) {
    let function = set.record(global);
    let mut frame = AbstractFrame::new(usize::from(function.registers), Slot::ANY);
    frame.slots.fill(Slot::ANY);
    let mut stage = Abstract::default();
    let solved = solve_set(&mut stage, set, DecodeContext::of(set.entry()), (global, frame));
    let solved = solved
        .into_iter()
        .flatten()
        .find(|solved| solved.source == global)
        .expect("the entry is solved");
    (stage, solved)
}

/// The global id of function `name` of file `file`, whose program is `program`.
fn global_of(set: &ProgramSet<'_>, file: usize, program: &ResidualProgram, name: &str) -> u32 {
    set.global(file, named(program, name) as u32)
}

/// The global function the function `global` returns, where it returns a closure.
fn returned_closure(set: &ProgramSet<'_>, global: u32) -> Option<u32> {
    let (stage, solved) = solve_entry(set, global);
    closure(&stage, solved.returned)
}

/// The global object site of the literal the function `global` returns, where it returns one.
fn returned_site(set: &ProgramSet<'_>, global: u32) -> Option<u32> {
    let (stage, solved) = solve_entry(set, global);
    let &[site] = stage.sites(solved.returned.value) else {
        return None;
    };
    match stage.allocation(site) {
        Allocation::ObjectLiteral { site, .. } | Allocation::ObjectPair { site, .. } => Some(site),
        _ => None,
    }
}

#[test]
fn each_file_of_a_set_numbers_its_closures_apart() {
    let (first, second) = (compile(FIRST), compile(SECOND));
    let set = ProgramSet::new(vec![&first, &second]).expect("the files share a key rule");
    let first_make = global_of(&set, 0, &first, "makeClosure");
    let second_make = global_of(&set, 1, &second, "makeClosure");
    let first_inner = returned_closure(&set, first_make).expect("the first closure is a closure");
    let second_inner = returned_closure(&set, second_make).expect("the second closure is a closure");
    assert_ne!(first_inner, second_inner, "each file's closure has its own global id");
    assert_eq!(set.file(first_inner), 0);
    assert_eq!(set.file(second_inner), 1);
}

#[test]
fn each_file_of_a_set_numbers_its_object_sites_apart() {
    let (first, second) = (compile(FIRST), compile(SECOND));
    let set = ProgramSet::new(vec![&first, &second]).expect("the files share a key rule");
    let first_make = global_of(&set, 0, &first, "makeObject");
    let second_make = global_of(&set, 1, &second, "makeObject");
    let first_site = returned_site(&set, first_make).expect("the first object is a literal");
    let second_site = returned_site(&set, second_make).expect("the second object is a literal");
    assert_ne!(first_site, second_site, "each file's literal has its own object site");
    assert_eq!(first_site, set.object_site(0, 0));
    assert_eq!(second_site, set.object_site(1, 0));
}
