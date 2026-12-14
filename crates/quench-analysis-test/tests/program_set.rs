//! A `ProgramSet` of files compiled apart (`staged::program_set`): each file's closures and object sites are
//! numbered globally, so the solve of one file's function over the set names that file's own ids.

mod common;

use common::{compile, named};
use quench_runtime::ResidualProgram;
use quench_runtime::bytecode::Constant;
use quench_runtime::staged::abstract_frame::{AbstractFrame, Slot};
use quench_runtime::staged::abstract_objects::Objects;
use quench_runtime::staged::abstract_program::{closure, solve_set};
use quench_runtime::staged::abstract_stage::Abstract;
use quench_runtime::staged::program_set::ProgramSet;
use quench_runtime::staged::abstract_flow::Solved;
use quench_runtime::staged::{Allocation, Operation};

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
    let solved = solve_set(&mut stage, set, (global, frame));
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

/// The first file stores `x` on an object. The second names another atom before `o` and `x`, so its local atom for
/// `x` is not the first file's.
const STORE_FIRST: &str = "var o = {x: 1}; o.x = 2;";
const STORE_SECOND: &str = "var p = 0; var o = {x: 1}; o.x = 2;";

/// The global atoms of the field stores (`SetField`) of global function `global` of `set`, each decoded under the
/// function's own file.
fn stored_atoms(set: &ProgramSet<'_>, global: u32) -> Vec<u32> {
    let context = set.context(global);
    set.instructions(global)
        .into_iter()
        .filter_map(|instruction| match Operation::<(), ()>::decode(instruction, context) {
            Some(Operation::SetField { atom, .. }) => Some(atom),
            _ => None,
        })
        .collect()
}

/// The local atom of `name` in `program`.
fn local_atom(program: &ResidualProgram, name: &str) -> u32 {
    let atom = (0..program.atoms.len()).find(|&atom| program.atoms.get(atom) == Some(name));
    atom.expect("the program names the atom") as u32
}

#[test]
fn each_file_of_a_set_stores_a_field_on_one_global_atom() {
    let (first, second) = (compile(STORE_FIRST), compile(STORE_SECOND));
    assert_ne!(local_atom(&first, "x"), local_atom(&second, "x"), "the files number x apart");
    let set = ProgramSet::new(vec![&first, &second]).expect("the files share a key rule");
    let x = set.atom(0, local_atom(&first, "x"));
    assert_eq!(set.atom(1, local_atom(&second, "x")), x, "both files name x by one global atom");
    assert_eq!(&*set.names()[x as usize], "x");
    assert!(stored_atoms(&set, set.global(0, 0)).contains(&x), "the first file stores x on the global atom");
    assert!(stored_atoms(&set, set.global(1, 0)).contains(&x), "the second file stores x on the global atom");
}

/// The first file keys `o` by `"k"`. The second names `"z"` first, so its pool index for `"k"` is not the first's.
const KEY_FIRST: &str = "var o = {}; o[\"k\"] = 1;";
const KEY_SECOND: &str = "var o = {}; o[\"z\"] = 0; o[\"k\"] = 1;";

/// The pool index of the string `text` in `program`'s constants.
fn local_text(program: &ResidualProgram, text: &str) -> usize {
    let found = program
        .constants
        .iter()
        .position(|constant| matches!(constant, Constant::String(s) if &**s == text));
    found.expect("the program holds the string")
}

#[test]
fn each_file_of_a_set_names_a_shared_string_by_one_text_id_and_key_atom() {
    let (first, second) = (compile(KEY_FIRST), compile(KEY_SECOND));
    assert_ne!(local_text(&first, "k"), local_text(&second, "k"), "the files number k apart");
    let set = ProgramSet::new(vec![&first, &second]).expect("the files share a key rule");
    let first_text = set.text(0, local_text(&first, "k")).expect("the first file's k is a string");
    let second_text = set.text(1, local_text(&second, "k")).expect("the second file's k is a string");
    assert_eq!(first_text, second_text, "both files name k by one global text id");
    assert_eq!(set.text_of(first_text), Some("k"));
    let objects = Objects::of(&set);
    let atom = objects.string_key(first_text).expect("k keys a property");
    assert_eq!(objects.string_key(second_text), Some(atom), "both files key k by one atom");
    assert_eq!(&*set.names()[atom as usize], "k");
}
