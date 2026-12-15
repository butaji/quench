//! A set of residual programs the abstract solver solves as one closed world, without
//! concatenating them. Each file keeps its own tables; the set numbers the functions globally
//! (`function`, `global`), unifies the atom names across files (`atom`, `names`), and gives each
//! body the decode tables and instructions of its own file (`context`, `instructions`).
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
//! (`bind_globals`), `abstract_flow/results.rs` (`resume`, `dead_after`), `abstract_program/scalarize.rs`.
//! - Not routed: `abstract_modules.rs` `local_slots` reads one file's own root (`functions.first()`) for
//!   its module records, which are per file (F).
//! - Closure allocations: `Allocation::in_set` (`allocation.rs`), applied where `abstract_flow/rows.rs`
//!   `decoded` decodes a row, maps `Allocation::Closure { function }` to `sibling(source, function)`.
//!
//! ### B. Decode tables (per file; a body decodes under its own file's). ROUTED
//! - `context(global)` is the decode context of a global function: its file's method sites and its
//!   file's constants (`Constant::from_pool` of its own pool, or the caller's for `single`). The solver
//!   takes each body's context from here (`abstract_program.rs` `propagate`, `common_fields`,
//!   `receiver_prefix`), so `DecodeContext::constant` and `DecodeContext::method_site` read the owning file.
//! - `instructions(global)` numbers each atom immediate (`Op::immediate_names_atom`) globally, so every
//!   decoded row yields global atoms: field and name atoms, and the `Effect::Store(atom)` of
//!   `abstract_prefix.rs`. The method sites' atoms and receiver paths are numbered the same way.
//! - String constants: `text(file, local)` gives a string constant its global text id. The ids are
//!   unified by content across files, and file 0 keeps its pool indices, so a single program's ids are
//!   its pool indices. `text_of(id)` reads the text, and `texts()` is the table the solver's readers
//!   use: `Objects::of` builds `string_keys` over it, and `abstract_arith.rs`, `abstract_host.rs`,
//!   `abstract_host/numbers.rs` and `abstract_objects/host_calls.rs` read texts through `Objects`.
//! - Constant arrays: `Allocation::in_set` gives a `ConstArray` its `constant(file, local)` id, and
//!   `constant_at(id, step)` types a constant under the file that holds it (the views' element reads).
//!
//! ### C. Atom table (program-global names; records carry atom ids)
//! - `program.atoms.iter()`, `abstract_objects/store.rs` (`Objects::of`, the name table): ROUTED,
//!   through `ProgramSet::names`.
//! - Scopes (`abstract_bindings/scopes.rs`): ROUTED. Every file's root declares its own globals,
//!   read through `ProgramSet::atom(file, local)`, and each root's slot rules come from its file.
//! - Host bindings (`abstract_host.rs` `bind_globals`): ROUTED. A header's name is read through
//!   `ProgramSet::atom(file, local)`, and a body is its file's root's child.
//! - Object literal keys (`store.rs` `Objects::literals`): ROUTED through `ProgramSet::atom`.
//! - Field sites (`program.field_sites`, `abstract_flow/results.rs` `dead_after`): the solver reads no
//!   atom of them; liveness reads only their registers, from the body's own file.
//! - NOT ROUTED: `abstract_modules.rs:366` (a root's local names, per file, see F).
//!
//! ### D. Site and argument tables (program-global; instructions carry indices)
//! - `program.object_sites`, `abstract_objects/store.rs` (`Objects::literals`): ROUTED. Each file's
//!   object sites follow the previous file's (`object_site`), and `Allocation::in_set` globalizes the
//!   sites of an object row.
//! - `program.method_arguments`, 6 reads. ROUTED for the calling function: `abstract_calls.rs` (`passed`)
//!   reads the window from the caller's own file, `set.function(source).0`, and `realize` hands that file
//!   to the host rows: `abstract_host/numbers.rs`, `abstract_objects/host_calls.rs`,
//!   `abstract_objects/delegation.rs`. A window is a range into its own file's table.
//! - `program.superinstructions`, `abstract_flow/results.rs` (`RegisterMasks::of`): the body's own file.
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
//!   `solve_set`, `project`, and `propagate`. The set carries the entry file's decode
//!   context (the caller's, for `single`; the file's own pool, for `new`).
//! - Single-program wrappers, unchanged for callers: `solve` and `project`, each building
//!   `ProgramSet::single(program, context)` once.
//!
//! ### Counts
//! Routed through the set: 19 of the 20 function-table reads (the twentieth, `abstract_modules.rs`,
//! reads one file's own root for its module records), the 6 `method_arguments` windows, the decode
//! tables, the string texts and atoms of every row. Not routed: the module records (F).
use std::collections::HashMap;
use std::rc::Rc;

use super::abstract_modules::ModuleLinks;
use super::{Constant, DecodeContext};
use crate::ResidualProgram;
use crate::bytecode::{Constant as Pool, Function, FunctionHeader, MethodSite, ReceiverPath, WideInstruction};

/// Why several programs cannot be solved as one closed world.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetError {
    /// File `file` keys its dynamic properties by a rule the entry file does not.
    KeyRule { file: usize },
}

/// A string's id in the set's text table. Only `ProgramSet` makes one (`text`, `find_text`), so a
/// text id always names a text of its set. Ids are global: only file 0's are its pool indices.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TextId(u32);

impl TextId {
    /// The position of the id in the set's text table.
    pub const fn index(self) -> u32 {
        self.0
    }
}

/// A constant's id in the set's constant table. An id names the constant of the file that holds its pool
/// index, so it decodes under that file's context (`ProgramSet::constant_at`). Only `ProgramSet` numbers a
/// file's constants globally (`constant`); `local` names a lone program's own pool index, which a set of one
/// numbers unchanged, and `Allocation::in_set` globalizes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ConstantId(u32);

impl ConstantId {
    /// The id of pool index `index` of a program read alone (`Allocation::decode`, before `in_set`).
    pub const fn local(index: u32) -> Self {
        Self(index)
    }

    /// The pool index the id names, in the program that holds it.
    pub const fn index(self) -> u32 {
        self.0
    }
}

/// The constant each pool index of a file types, as the file's rows decode it (`DecodeContext::constant_at`).
type ConstantAt<'a> = Box<dyn Fn(usize) -> Option<Constant> + 'a>;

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
    /// Per file, its method sites with their atoms global, as its rows decode them.
    method_sites: Vec<Vec<MethodSite>>,
    /// Per file, the constant each pool index types.
    constants: Vec<ConstantAt<'a>>,
    /// The global text table, by global text id: the text a string id names, or `None` for an id that
    /// names no text (a `StringUnits` or a non-string constant's slot).
    texts: Vec<Option<Rc<str>>>,
    /// Per file, each pool index's global text id, where the constant is a string.
    text_ids: Vec<Vec<Option<TextId>>>,
    /// The global constant id of each file's pool index 0.
    constant_bases: Vec<u32>,
    /// The module cells of the files: each import slot reads its exporter's cell. Empty until `with_links`.
    links: ModuleLinks,
}

impl<'a> ProgramSet<'a> {
    /// The set of `files`, in order. One key rule serves the whole solve, so every file must share
    /// the entry file's. Each file's constants are its own pool's (`Constant::from_pool`), with their
    /// strings given the set's text ids.
    #[cfg(not(stencil_build))]
    pub fn new(files: Vec<&'a ResidualProgram>) -> Result<Self, SetError> {
        let rule = files.first().map(|program| program.key_rule);
        if let Some(file) = files.iter().position(|program| Some(program.key_rule) != rule) {
            return Err(SetError::KeyRule { file });
        }
        let sites = files.iter().map(|&program| DecodeContext::of(program).method_sites).collect();
        let (texts, text_ids) = unify_texts(&files);
        let constants = files
            .iter()
            .zip(&text_ids)
            .map(|(&program, ids)| pool(program, ids.clone(), move |index| Constant::from_pool(program, index)))
            .collect();
        Ok(Self::build(files, sites, constants, texts, text_ids))
    }

    /// A set of one program, whose global ids and atoms are its own. Its rows decode under `context`,
    /// the caller's tables unchanged: its string ids are its pool indices, as `unify_texts` numbers them,
    /// and the context types its other constants.
    #[cfg(not(stencil_build))]
    pub fn single(program: &'a ResidualProgram, context: DecodeContext<'a>) -> Self {
        let (texts, text_ids) = unify_texts(&[program]);
        let constants = pool(program, text_ids[0].clone(), move |index| context.constant(index));
        Self::build(vec![program], vec![context.method_sites], vec![constants], texts, text_ids)
    }

    /// The numbering of `files`, which the constructors have checked. `sites`, `constants` and `text_ids`
    /// hold each file's method sites, constants and text ids, in file order; `texts` is the text table.
    fn build(
        files: Vec<&'a ResidualProgram>,
        sites: Vec<&'a [MethodSite]>,
        constants: Vec<ConstantAt<'a>>,
        texts: Vec<Option<Rc<str>>>,
        text_ids: Vec<Vec<Option<TextId>>>,
    ) -> Self {
        let mut bases = Vec::with_capacity(files.len());
        let mut object_bases = Vec::with_capacity(files.len());
        let (mut functions, mut objects) = (0u32, 0u32);
        for program in &files {
            bases.push(functions);
            object_bases.push(objects);
            functions += program.function_count() as u32;
            objects += program.object_sites.len() as u32;
        }
        let (names, atoms) = unify_atoms(&files);
        let constant_bases = prefix_starts(files.iter().map(|program| program.constants.len()));
        let method_sites: Vec<Vec<MethodSite>> = sites
            .iter()
            .zip(&atoms)
            .map(|(file_sites, map)| file_sites.iter().map(|site| global_site(site, map)).collect())
            .collect();
        Self {
            files,
            bases,
            object_bases,
            names,
            atoms,
            method_sites,
            constants,
            texts,
            text_ids,
            constant_bases,
            links: ModuleLinks::default(),
        }
    }

    /// The set with `links`: each file's import slots read their exporters' cells (`ModuleLinks::cell`), where
    /// the files are modules. Without links every slot is its own cell.
    pub fn with_links(mut self, links: ModuleLinks) -> Self {
        self.links = links;
        self
    }

    /// The module links of the set (`with_links`).
    pub fn links(&self) -> &ModuleLinks {
        &self.links
    }

    /// The global id of each file's root function (its local function 0), in file order.
    pub fn roots(&self) -> impl Iterator<Item = u32> + '_ {
        self.bases.iter().copied()
    }

    /// The first file. Its atoms keep their ids, and its function 0 is the set's root.
    pub fn entry(&self) -> &'a ResidualProgram {
        self.files[0]
    }

    /// The residual program of file `file`.
    pub fn program(&self, file: usize) -> &'a ResidualProgram {
        self.files[file]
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

    /// The decode context of global function `global`: its file's method sites and constants, the
    /// tables its rows decode against.
    pub fn context(&self, global: u32) -> DecodeContext<'_> {
        let file = self.file(global);
        DecodeContext {
            constants: &[],
            constant_at: Some(&*self.constants[file]),
            method_sites: self.method_sites[file].as_slice(),
        }
    }

    /// The instructions of global function `global`, with each atom immediate numbered as the set
    /// numbers its file's atoms, so a decode of them names global atoms.
    pub fn instructions(&self, global: u32) -> Vec<WideInstruction> {
        let file = self.file(global);
        let (program, local) = self.function(global);
        program
            .function(local as usize)
            .instructions()
            .map(|instruction| self.renumber(file, instruction))
            .collect()
    }

    /// `instruction`, its atom immediate (where it names one) replaced by the global atom of file `file`.
    fn renumber(&self, file: usize, instruction: WideInstruction) -> WideInstruction {
        if instruction.op().immediate_names_atom(instruction.b()) {
            instruction.with_imm(self.atom(file, instruction.imm()))
        } else {
            instruction
        }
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

    /// The global text id of local constant `local` of file `file`, where the constant is a string.
    pub fn text(&self, file: usize, local: usize) -> Option<TextId> {
        self.text_ids[file].get(local).copied().flatten()
    }

    /// The text of global text id `text`, where the id names a string (not a `StringUnits`).
    pub fn text_of(&self, text: TextId) -> Option<&str> {
        self.texts.get(text.index() as usize)?.as_deref()
    }

    /// The first text id whose text is `text`, where the set holds one.
    pub fn find_text(&self, text: &str) -> Option<TextId> {
        let index = self.texts.iter().position(|entry| entry.as_deref() == Some(text))?;
        Some(TextId(index as u32))
    }

    /// The text id of the empty string, which every set holds (`unify_texts` appends it): the message an Error record
    /// holds where its construction passed none (`error_class::MESSAGE_WORD`).
    pub fn empty_text(&self) -> TextId {
        self.find_text("").expect("every set holds the empty string")
    }

    /// The global text table, by global text id (`text_of`).
    pub fn texts(&self) -> &[Option<Rc<str>>] {
        &self.texts
    }

    /// The global id of pool index `local` of file `file`.
    pub fn constant(&self, file: usize, local: u32) -> ConstantId {
        ConstantId(self.constant_bases[file] + local)
    }

    /// The constant `step` places after constant `id` in its file, typed under that file's decode context,
    /// so a run of constants reads the file that holds it. `None` past the file's pool.
    pub fn constant_at(&self, id: ConstantId, step: usize) -> Option<Constant> {
        let file = self.constant_bases.partition_point(|&base| base <= id.0) - 1;
        let local = (id.0 - self.constant_bases[file]) as usize + step;
        (self.constants[file])(local)
    }
}

/// The start of each of a run of blocks with the given lengths, in order: block `i` begins at the sum of
/// the lengths before it.
fn prefix_starts(lengths: impl Iterator<Item = usize>) -> Vec<u32> {
    let mut total = 0u32;
    lengths
        .map(|length| {
            let start = total;
            total += length as u32;
            start
        })
        .collect()
}

/// The constants of `program`: a string pool index takes its global text id (`ids`: each pool index's,
/// as `unify_texts` numbers them), and every other index is typed by `typed`.
#[cfg(not(stencil_build))]
fn pool<'a>(
    program: &'a ResidualProgram,
    ids: Vec<Option<TextId>>,
    typed: impl Fn(usize) -> Option<Constant> + 'a,
) -> ConstantAt<'a> {
    Box::new(move |index| match program.constants.get(index)? {
        Pool::String(_) | Pool::StringUnits(_) => Some(Constant::text(ids.get(index).copied().flatten()?)),
        _ => typed(index),
    })
}

/// The text table under construction: each id's text, and the id a text's content first took.
#[derive(Default)]
struct Texts {
    texts: Vec<Option<Rc<str>>>,
    ids: HashMap<Rc<str>, u32>,
}

impl Texts {
    /// A new id holding `text`, unless `unify` and an earlier id holds the same text, which it then takes.
    fn add(&mut self, text: Option<&Rc<str>>, unify: bool) -> u32 {
        let known = text.and_then(|text| self.ids.get(&**text).copied()).filter(|_| unify);
        known.unwrap_or_else(|| {
            let id = self.texts.len() as u32;
            if let Some(text) = text {
                self.ids.entry(Rc::clone(text)).or_insert(id);
            }
            self.texts.push(text.map(Rc::clone));
            id
        })
    }
}

/// The global text table of `files`, and each file's pool index to text id map. Every pool index takes
/// its own id, so file 0's ids are its pool indices (and a single program's). A later file's string takes
/// the id of an earlier file's string with the same content.
fn unify_texts(files: &[&ResidualProgram]) -> (Vec<Option<Rc<str>>>, Vec<Vec<Option<TextId>>>) {
    let mut table = Texts::default();
    let mut maps = Vec::with_capacity(files.len());
    for (file, program) in files.iter().enumerate() {
        let mut map = Vec::with_capacity(program.constants.len());
        for constant in program.constants.iter() {
            let (text, string) = match constant {
                Pool::String(text) => (Some(text), true),
                Pool::StringUnits(_) => (None, true),
                _ => (None, false),
            };
            let id = TextId(table.add(text, file > 0));
            map.push(string.then_some(id));
        }
        maps.push(map);
    }
    // Appended past every pool index, so no pool index's id shifts: a construction with no message holds the empty string.
    let empty: Rc<str> = Rc::from("");
    table.add(Some(&empty), true);
    (table.texts, maps)
}

/// `site` with the atoms it names (its own, and its receiver path's) as the set numbers them, through
/// `atoms`, its file's atom map.
fn global_site(site: &MethodSite, atoms: &[u32]) -> MethodSite {
    let path = site.receiver_path.get().map(|(atom, cache)| (atoms[atom as usize], cache));
    MethodSite {
        atom: atoms[site.atom as usize],
        receiver_path: ReceiverPath::from(path),
        ..*site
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
