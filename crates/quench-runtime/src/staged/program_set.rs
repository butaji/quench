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
//! - Closure allocations: `Allocation::in_set` (`allocation.rs`), applied where `abstract_flow.rs`
//!   `decoded` decodes a row, maps `Allocation::Closure { function }` to `sibling(source, function)`.
//!   The interpreter's `protocol_literals.rs` (`LiteralStep::Closure`) keeps the local id: the solver
//!   never reaches it, since `MakeClosure` decodes through `Decoder::Literal` (`Allocation::decode`).
//!
//! ### B. Constant pool (program-global; instructions carry pool indices). NOT ROUTED
//! - `program.constants.iter()`, `abstract_keys.rs:36` (`string_keys`): the pool index is the key.
//! - `program.constants.iter().position` / `.get`, `abstract_host.rs:165,262`. The host's literal
//!   names (`bare.strings`) are the entry file's constants; a row of another file reads its own pool.
//! - `program.constants.get`, `abstract_host/numbers.rs:84`, `abstract_objects/host_calls.rs:126`.
//! - `DecodeContext::constant` (`abstract_flow.rs`): the constants come from the caller, which
//!   builds the context outside the solver (`DecodeContext::of` carries none).
//!
//! ### C. Atom table (program-global names; records carry atom ids)
//! - `program.atoms.iter()`, `abstract_objects/store.rs` (`Objects::of`, the name table): ROUTED,
//!   through `ProgramSet::names`.
//! - Scopes (`abstract_bindings/scopes.rs`): ROUTED. Every file's root declares its own globals,
//!   read through `ProgramSet::atom(file, local)`, and each root's slot rules come from its file.
//! - Host bindings (`abstract_host.rs` `bind_globals`): ROUTED. A header's name is read through
//!   `ProgramSet::atom(file, local)`, and a body is its file's root's child.
//! - NOT ROUTED: `abstract_modules.rs:366` (a root's local names, per file, see F); the atoms of
//!   `root_slot_rule` are per file (routed through scopes above).
//! - NOT ROUTED: atoms read through a row's own file. The solver decodes every body with the one
//!   `DecodeContext` the caller gives (the entry file's): field sites' atoms (`results.rs`
//!   `RegisterMasks::of`), method sites (`DecodeContext::method_sites`), the `Effect::Store(atom)` of
//!   `abstract_prefix.rs`, and `Function::name` / `local_atoms` of a non-entry record. Each needs the
//!   owning file at the read, which the context does not carry.
//! - NOT ROUTED: string keys (`abstract_keys.rs` `string_keys`, `abstract_arith.rs:115`): indexed by
//!   the constant index of the owning file.
//!
//! ### D. Site and argument tables (program-global; instructions carry indices)
//! - `program.object_sites`, `abstract_objects/store.rs` (`Objects::literals`): ROUTED. Each file's
//!   object sites follow the previous file's (`object_site`), and `Allocation::in_set` globalizes the
//!   sites of an object row.
//! - `program.field_sites`, `abstract_flow/results.rs` (`RegisterMasks::of`): NOT ROUTED (see C).
//! - `program.superinstructions`, `abstract_flow/results.rs` (`RegisterMasks::of`): NOT ROUTED.
//! - `program.method_arguments`, 6 reads. ROUTED for the calling function: `abstract_calls.rs` (`passed`)
//!   reads the window from the caller's own file, `set.function(source).0`, and `realize` hands that file
//!   to the host rows: `abstract_host/numbers.rs`, `abstract_objects/host_calls.rs`,
//!   `abstract_objects/delegation.rs`. A window is a range into its own file's table.
//! - `program.method_sites`: no direct read in the solver set; it enters through
//!   `DecodeContext::of` (`decode.rs`), built by callers (see C).
//! - `program.regexp_literal_sites`, `program.cache_sites`: not read by the solver set.
//!
//! ### E. Per-program scalars (must agree across the set)
//! - `program.key_rule`: ROUTED. `ProgramSet::new` returns `SetError::KeyRule` unless every file's
//!   rule is the entry file's, and `Objects::of` reads the entry's.
//! - `root_slot_rule` is per file: `Scopes::of` gives each parentless function its file's rules.
//!
//! ### F. Module records (per-file; already linked through request indices)
//! - `program.module_imports()`, `program.module_link_plan`, `program.module_requests`
//!   (`abstract_modules.rs`). Each file's requests map to files through `LinkedFile::requests`, so these
//!   stay per-file.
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
//! Routed through the set: 19 of the 20 function-table reads (the twentieth, `abstract_modules.rs`,
//! reads one file's own root for its module records), and the 6 `method_arguments` windows. Closure
//! allocations and object-site allocations are globalized at decode. Scopes, host bindings and the
//! object literals read per file. Not routed: the constant pool (5 reads), the row-scoped atoms and
//! string keys (C), and the module records (F).
use std::collections::HashMap;
use std::rc::Rc;

use crate::ResidualProgram;
use crate::bytecode::{Function, FunctionHeader};

/// Why several programs cannot be solved as one closed world.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetError {
    /// File `file` keys its dynamic properties by a rule the entry file does not.
    KeyRule { file: usize },
}

/// Several residual programs, numbered as one. A file's functions and object sites follow the
/// previous file's, and a file's atoms are unified by name with the atoms of the files before it.
pub struct ProgramSet<'a> {
    files: Vec<&'a ResidualProgram>,
    /// The global id of each file's function 0.
    bases: Vec<u32>,
    /// The global id of each file's object site 0.
    object_bases: Vec<u32>,
    /// The global atom names, by global atom.
    names: Vec<Rc<str>>,
    /// Per file, each local atom's global atom.
    atoms: Vec<Vec<u32>>,
}

impl<'a> ProgramSet<'a> {
    /// The set of `files`, in order. One key rule serves the whole solve, so every file must share
    /// the entry file's.
    pub fn new(files: Vec<&'a ResidualProgram>) -> Result<Self, SetError> {
        let rule = files.first().map(|program| program.key_rule);
        match files.iter().position(|program| Some(program.key_rule) != rule) {
            Some(file) => Err(SetError::KeyRule { file }),
            None => Ok(Self::build(files)),
        }
    }

    /// A set of one program, whose global ids and atoms are its own.
    pub fn single(program: &'a ResidualProgram) -> Self {
        Self::build(vec![program])
    }

    /// The numbering of `files`, which the constructors have checked.
    fn build(files: Vec<&'a ResidualProgram>) -> Self {
        let mut bases = Vec::with_capacity(files.len());
        let mut object_bases = Vec::with_capacity(files.len());
        let (mut functions, mut sites) = (0u32, 0u32);
        for program in &files {
            bases.push(functions);
            object_bases.push(sites);
            functions += program.function_count() as u32;
            sites += program.object_sites.len() as u32;
        }
        let (names, atoms) = unify_atoms(&files);
        Self {
            files,
            bases,
            object_bases,
            names,
            atoms,
        }
    }

    /// The first file. Its atoms keep their ids, and its function 0 is the set's root.
    pub fn entry(&self) -> &'a ResidualProgram {
        self.files[0]
    }

    /// Each file with its index, in order.
    pub fn programs(&self) -> impl Iterator<Item = (usize, &'a ResidualProgram)> + '_ {
        self.files.iter().copied().enumerate()
    }

    /// The number of functions of every file.
    pub fn function_count(&self) -> usize {
        self.files.iter().map(|program| program.function_count()).sum()
    }

    /// The index of the file that defines global function `global` (in a non-empty set).
    pub fn file(&self, global: u32) -> usize {
        self.bases.partition_point(|&base| base <= global) - 1
    }

    /// The file that defines global function `global` (in a non-empty set), and that function's
    /// local id there.
    pub fn function(&self, global: u32) -> (&'a ResidualProgram, u32) {
        let file = self.file(global);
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

    /// The global object site of object site `local` of file `file`.
    pub fn object_site(&self, file: usize, local: u32) -> u32 {
        self.object_bases[file] + local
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
