//! A `ProgramSet` of files compiled apart (`staged::program_set`): each file's closures and object sites are
//! numbered globally, so the solve of one file's function over the set names that file's own ids.

mod common;
use quench_runtime::bytecode::Atom;

use common::{compile, named};
use quench_runtime::bytecode::Constant;
use quench_runtime::staged::abstract_bindings::{Binding, Scopes};
use quench_runtime::staged::abstract_modules::{LinkedFile, ModuleLinks};
use quench_runtime::{Engine, ResidualProgram};
use quench_runtime::staged::abstract_frame::{AbstractFrame, Slot};
use quench_runtime::staged::abstract_objects::Objects;
use quench_runtime::staged::abstract_program::{closure, solve_modules, solve_set};
use quench_runtime::staged::abstract_stage::{Abstract, Site};
use quench_runtime::staged::lifetime::{Placed, plans};
use quench_runtime::typed_ir::Type;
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
fn stored_atoms(set: &ProgramSet<'_>, global: u32) -> Vec<Atom> {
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
fn local_atom(program: &ResidualProgram, name: &str) -> Atom {
    let atom = (0..program.atoms.len()).find(|&atom| program.atoms.get(atom) == Some(name));
    quench_runtime::bytecode::Atom::from_raw(u32::try_from(atom.expect("the program names the atom")).unwrap())
}

#[test]
fn each_file_of_a_set_stores_a_field_on_one_global_atom() {
    let (first, second) = (compile(STORE_FIRST), compile(STORE_SECOND));
    assert_ne!(local_atom(&first, "x"), local_atom(&second, "x"), "the files number x apart");
    let set = ProgramSet::new(vec![&first, &second]).expect("the files share a key rule");
    let x = set.atom(0, local_atom(&first, "x").raw());
    assert_eq!(set.atom(1, local_atom(&second, "x").raw()), x, "both files name x by one global atom");
    assert_eq!(&*set.names()[x.index()], "x");
    assert!(stored_atoms(&set, set.global(0, 0)).contains(&x), "the first file stores x on the global atom");
    assert!(stored_atoms(&set, set.global(1, 0)).contains(&x), "the second file stores x on the global atom");
}

/// Keep the keys as values. Literal bracket keys lower directly to named field
/// stores, which carry atoms and need no entry in the string constant pool.
const KEY_FIRST: &str = "var o = {}; var key = \"k\"; o[key] = 1; o.k;";
const KEY_SECOND: &str = "var o = {}; var z = \"z\"; o[z] = 0; var key = \"k\"; o[key] = 1; o.k;";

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
    assert_eq!(&*set.names()[atom.index()], "k");
}

/// The module `source`, compiled as a file of its own.
fn compile_module(source: &str) -> ResidualProgram {
    Engine::specialize_module(source, "module.mjs").unwrap_or_else(|errors| panic!("{errors:?}"))
}

/// The root slot of the local `name` of the module `program`: the slot its root function holds it in.
fn root_slot(program: &ResidualProgram, name: &str) -> u16 {
    let root = program.function(0);
    let position = root
        .local_atoms
        .iter()
        .position(|&atom| program.atoms.get(atom.index()) == Some(name));
    u16::try_from(position.expect("the module's root holds the local")).expect("the slot fits a u16")
}

/// File 0 exports `n`. File 1 imports it and reads it.
const EXPORTER: &str = "export let n = 41;";
const IMPORTER: &str = "import { n } from './0'; var m = n + 1;";

#[test]
fn an_import_and_its_exporter_share_one_binding() {
    let (exporter, importer) = (compile_module(EXPORTER), compile_module(IMPORTER));
    let files = [
        LinkedFile::of(&exporter, Vec::new()).expect("the exporter links"),
        LinkedFile::of(&importer, vec![0]).expect("the importer links"),
    ];
    let links = ModuleLinks::of(&files).expect("the import resolves to the exporter's cell");
    let set = ProgramSet::new(vec![&exporter, &importer]).expect("the files share a key rule").with_links(links);
    let (exported_slot, imported_slot) = (root_slot(&exporter, "n"), root_slot(&importer, "n"));
    let store = Scopes::of(&set).slot(set.global(0, 0), exported_slot);
    let read = Scopes::of(&set).slot(set.global(1, 0), imported_slot);
    assert_eq!(read, store, "the import's read and the exporter's store name one binding");
    assert_eq!(store, Binding::Slot { owner: set.global(0, 0), slot: exported_slot });
}

#[test]
fn an_unlinked_import_is_its_own_binding() {
    let (exporter, importer) = (compile_module(EXPORTER), compile_module(IMPORTER));
    let set = ProgramSet::new(vec![&exporter, &importer]).expect("the files share a key rule");
    let store = Scopes::of(&set).slot(set.global(0, 0), root_slot(&exporter, "n"));
    let read = Scopes::of(&set).slot(set.global(1, 0), root_slot(&importer, "n"));
    assert_ne!(read, store, "without links the import is not the exporter's cell");
}

/// Every field has a place, as the storage gives it when the program compiles.
fn every_field_placed(_: Site, _: Atom) -> bool {
    true
}

#[test]
fn a_module_body_record_of_a_second_file_is_static() {
    let (first, second) = (compile_module("export let n = 41;"), compile_module("export var o = {x: 1};"));
    let set = ProgramSet::new(vec![&first, &second]).expect("the files share a key rule");
    let mut stage = Abstract::default();
    let solved = solve_modules(&mut stage, &set, &[0, 1]);
    let body = set.global(1, 0);
    let placements: Vec<Placed> = plans(Some(&set), &stage, &solved, &every_field_placed)
        .iter()
        .map(Placed::mint)
        .filter(|plan| plan.origin().map(|(owner, _)| owner) == Some(body))
        .collect();
    assert!(
        matches!(placements.as_slice(), [Placed::Static(_)]),
        "the second file's body makes its literal once per run: {placements:?}"
    );
}

/// File 0 stores its export on every path. File 1 calls a function that reads the import, so the read runs after
/// file 0's body has returned.
const STORES_EXPORT: &str = "export var n = 41;";
const READS_IMPORT_IN_CALL: &str = "import { n } from './0'; export function read() { return n; } read();";

#[test]
fn an_import_stored_by_every_path_of_its_exporter_excludes_undefined() {
    let (exporter, importer) = (compile_module(STORES_EXPORT), compile_module(READS_IMPORT_IN_CALL));
    let files = [
        LinkedFile::of(&exporter, Vec::new()).expect("the exporter links"),
        LinkedFile::of(&importer, vec![0]).expect("the importer links"),
    ];
    let links = ModuleLinks::of(&files).expect("the import resolves to the exporter's cell");
    let set = ProgramSet::new(vec![&exporter, &importer]).expect("the files share a key rule").with_links(links);
    let mut stage = Abstract::default();
    let solved = solve_modules(&mut stage, &set, &[0, 1]);
    let read = set.global(1, named(&importer, "read") as u32);
    let returned = solved[read as usize].as_ref().expect("read is solved").returned;
    assert!(returned.ty.is_subtype(Type::NUMBER), "read returns {returned:?}");
}

