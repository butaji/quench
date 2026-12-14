//! A set of residual programs the abstract solver solves as one closed world, without
//! concatenating them. Each file keeps its own tables; the set numbers the functions globally
//! (`function`, `global`) and unifies the atom names across files (`atom`, `names`).
//!
//! ## Inventory: where the solver reads a `ResidualProgram`
//!
//! The solver set is `staged/abstract_*.rs`, `staged/abstract_*/*.rs` and `staged/allocation.rs`.
//! Each read is classified: **per-function** (fine once a function has a global id mapping to
//! `(file, local)`), **program-global** (a table indexed by ids that instructions carry, so it
//! needs a remap when files are merged), or **per-file scalar** (must agree across the set).
//!
//! ### A. Function table (per-function; global id -> (file, local) suffices). ROUTED
//! The solver holds a `ProgramSet` and reads every function through `record`, `header`, `function`,
//! `function_count` and `sibling`: `abstract_program.rs` (`Calls`, `propagate`), `abstract_calls.rs`,
//! `abstract_prefix.rs`, `abstract_bindings/scopes.rs`, `abstract_bindings.rs`, `abstract_host.rs`
//! (`bind_globals`), `abstract_flow/results.rs` (`resume`, `dead_after`), `abstract_program/scalarize.rs`
//! and `abstract_program/module_cells.rs`.
//! - Not routed: `abstract_modules.rs` `local_slots` reads one file's own root (`functions.first()`) for
//!   its module records, which are per file (F).
//! - Not routed: closure allocations name their function (`Allocation::Closure { function }`), a local id
//!   of the decoding file. Both decoders need it globalized with `sibling(source, function)`:
//!   `allocation.rs` (`Allocation::decode`, reached from `abstract_flow.rs` `row`) and
//!   `protocol_literals.rs` (`LiteralStep::Closure`). Single-program: the local id is the global one.
//!
//! ### B. Constant pool (program-global; instructions carry pool indices)
//! - `program.constants.iter()`, `abstract_keys.rs:36` (`string_keys`): the pool index is the key.
//! - `program.constants.iter().position` / `.get`, `abstract_host.rs:165,262`.
//! - `program.constants.get`, `abstract_host/numbers.rs:84`, `abstract_objects/host_calls.rs:126`.
//! - `DecodeContext::constant` (`abstract_flow.rs:136`): the constants come from the caller, which
//!   builds the context outside the solver (`DecodeContext::of` carries none).
//!
//! ### C. Atom table (program-global names; records carry atom ids)
//! - `program.atoms.iter()`, `abstract_objects/store.rs:22` (`Objects::of`, the name table):
//!   ROUTED, now read through `ProgramSet::names`.
//! - `program.atoms.len()`, `abstract_bindings/scopes.rs:57` (initial host bindings per atom).
//! - `program.atoms.get`, `abstract_host.rs:157` (a header's name) and `abstract_modules.rs:366`
//!   (a root's local names).
//! - `root_slot_rule` (`bytecode/residual_queries.rs`), read at `abstract_bindings/scopes.rs:55`:
//!   returns `GlobalVar(atom)` / `GlobalLexical(atom)`.
//! - Atoms embedded in records, all program-global: field sites' atoms (`results.rs:419` through
//!   `RegisterMasks::of`), method sites' atoms (`DecodeContext::method_sites`), object sites'
//!   atoms (`store.rs:39`), `Function::name` and `local_atoms`, and the `Effect::Store(atom)` of
//!   `abstract_prefix.rs`. `ResidualProgram::remap_atoms` (`bytecode/remap_atoms.rs`) already
//!   rewrites all of these in place, so a file can be merged by remapping it once.
//!
//! ### D. Site and argument tables (program-global; instructions carry indices)
//! - `program.object_sites`, `abstract_objects/store.rs:37` (`Objects::literals`): ROUTED.
//! - `program.field_sites`, `abstract_flow/results.rs:419` (`RegisterMasks::of`).
//! - `program.superinstructions`, `abstract_flow/results.rs:420` (`RegisterMasks::of`).
//! - `program.method_arguments`, 6 reads. ROUTED for the calling function: `abstract_calls.rs` (`passed`)
//!   reads the window from the caller's own file, `set.function(source).0`, and `realize` hands that file
//!   to the host rows: `abstract_host/numbers.rs:20`, `abstract_objects/host_calls.rs:64,84,103`,
//!   `abstract_objects/delegation.rs:24`. A window is a range into its own file's table.
//! - `program.method_sites`: no direct read in the solver set; it enters through
//!   `DecodeContext::of` (`decode.rs`), built by callers.
//! - `program.regexp_literal_sites`, `program.cache_sites`: not read by the solver set.
//!
//! ### E. Per-program scalars (must agree across the set)
//! - `program.key_rule`, `abstract_objects/store.rs:36` (`Objects::key_rule`) and
//!   `abstract_keys.rs:40`. One key rule for the whole set.
//! - `root_slot_rule` and `root_variables_are_local` use the root function (file-local, with C).
//!
//! ### F. Module records (per-file; already linked through request indices)
//! - `program.module_imports()`, `program.module_link_plan`, `program.module_requests`
//!   (`abstract_modules.rs:340,344,382`). Each file's requests map to files through
//!   `LinkedFile::requests`, so these stay per-file.
//!
//! ### G. Entry points
//! - Set-based: `Abstract::bind_program`, `Bindings::of`, `Objects::of`, `Scopes::of`, `bind_globals`,
//!   `solve_set`, `project_exporting_set`, and `propagate`; `Body::solve` and the `program` slot of
//!   `abstract_flow.rs` / `results.rs` carry `Option<(&ProgramSet, u32, &mut Calls)>`.
//! - Single-program wrappers, unchanged for callers: `solve`, `project`, `project_seeded` and
//!   `project_exporting`, each building `ProgramSet::single(program)` once.
//! - Host rows take the caller's own file as `&ResidualProgram` (constants, argument windows).
//!
//! ### Counts
//! Routed through the set: 19 of the 20 function-table reads (the twentieth, `abstract_modules.rs:362`,
//! reads one file's own root for its module records), and the 6 `method_arguments` windows (through
//! the caller's file). Still per file or per entry file: the constant pool (5), the atom
//! reads (4), the object and key tables (`Objects::of` reads `object_sites` and `key_rule` of the entry
//! file), and the module records (3). Closure allocations keep local function ids (see A).
use std::collections::HashMap;
use std::rc::Rc;

use crate::ResidualProgram;
use crate::bytecode::{Function, FunctionHeader};

/// Several residual programs, numbered as one. A file's functions follow the previous file's,
/// and a file's atoms are unified by name with the atoms of the files before it.
pub struct ProgramSet<'a> {
    files: Vec<&'a ResidualProgram>,
    /// The global id of each file's function 0.
    bases: Vec<u32>,
    /// The global atom names, by global atom.
    names: Vec<Rc<str>>,
    /// Per file, each local atom's global atom.
    atoms: Vec<Vec<u32>>,
}

impl<'a> ProgramSet<'a> {
    /// The set of `files`, in order.
    pub fn new(files: Vec<&'a ResidualProgram>) -> Self {
        let mut bases = Vec::with_capacity(files.len());
        let mut total: u32 = 0;
        for program in &files {
            bases.push(total);
            total += program.function_count() as u32;
        }
        let (names, atoms) = unify_atoms(&files);
        Self {
            files,
            bases,
            names,
            atoms,
        }
    }

    /// A set of one program, whose global ids and atoms are its own.
    pub fn single(program: &'a ResidualProgram) -> Self {
        Self::new(vec![program])
    }

    /// The first file. Its atoms keep their ids, and its function 0 is the set's root.
    pub fn entry(&self) -> &'a ResidualProgram {
        self.files[0]
    }

    /// The number of functions of every file.
    pub fn function_count(&self) -> usize {
        self.files.iter().map(|program| program.function_count()).sum()
    }

    /// The file that defines global function `global` (in a non-empty set), and that function's
    /// local id there.
    pub fn function(&self, global: u32) -> (&'a ResidualProgram, u32) {
        let file = self.bases.partition_point(|&base| base <= global) - 1;
        (self.files[file], global - self.bases[file])
    }

    /// The record of global function `global`.
    pub fn record(&self, global: u32) -> &'a Function {
        let (file, local) = self.function(global);
        file.function(local as usize)
    }

    /// The header of global function `global`, which reads no record.
    pub fn header(&self, global: u32) -> FunctionHeader {
        let (file, local) = self.function(global);
        file.functions[local as usize].header()
    }

    /// The global id of function `local` of the file that defines global function `global`.
    pub fn sibling(&self, global: u32, local: u32) -> u32 {
        global - self.function(global).1 + local
    }

    /// The global id of function `local` of file `file`.
    pub fn global(&self, file: usize, local: u32) -> u32 {
        self.bases[file] + local
    }

    /// The global atom of atom `local` of file `file`.
    pub fn atom(&self, file: usize, local: u32) -> u32 {
        self.atoms[file][local as usize]
    }

    /// The global atom names, by global atom.
    pub fn names(&self) -> &[Rc<str>] {
        &self.names
    }
}

/// The global atom names of `files`, and each file's atoms among them. The first file keeps its
/// atom ids as they are; a later file's atom that names an earlier atom takes that atom's id.
fn unify_atoms(files: &[&ResidualProgram]) -> (Vec<Rc<str>>, Vec<Vec<u32>>) {
    let mut names: Vec<Rc<str>> = Vec::new();
    let mut by_name: HashMap<Rc<str>, u32> = HashMap::new();
    let mut maps = Vec::with_capacity(files.len());
    for (file, program) in files.iter().enumerate() {
        let mut map = Vec::with_capacity(program.atoms.len());
        for name in program.atoms.iter() {
            let known = by_name.get(name).copied().filter(|_| file > 0);
            let global = known.unwrap_or_else(|| {
                let text: Rc<str> = Rc::from(name);
                let global = names.len() as u32;
                by_name.entry(Rc::clone(&text)).or_insert(global);
                names.push(text);
                global
            });
            map.push(global);
        }
        maps.push(map);
    }
    (names, maps)
}
