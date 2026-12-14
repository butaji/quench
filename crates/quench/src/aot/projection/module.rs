//! The program's object: the image's shared state (`Image`: the calling convention, the data objects and the support
//! edges every function imports) and the one unit of the image's set of files (`Unit`: the set's one solve, the storage
//! and facts it proves, the functions it reaches with their declarations, and the module cells). Every function is
//! numbered and named by its global id in the set, and defined by its rows (`function`). A single file is a set of one.
use super::files::Closed;
use super::function::{self, Signature};
use super::refusal::{FunctionRefusal, ProgramRefusal, Refused, Rule};
use super::statics::{Data, RootedData};
use super::temperature;
use quench_emit::jit_backend::CompileLevel;
use quench_layers::engine::closed::Storage;
use quench_layers::engine::closed_code as code;
use quench_layers::engine::closed_code::frontend::{Builder, FunctionBuilderContext};
use quench_layers::engine::closed_code::ir::{self, AbiParam, types};
use quench_layers::engine::{NATIVE_FUNCTION_NAMESPACE, NativeFunction, Temperature, emit_native_module_with_sites};
use quench_runtime::ResidualProgram;
use quench_runtime::staged::abstract_bindings::ImportAccess;
use quench_runtime::staged::abstract_flow::Solved;
use quench_runtime::staged::abstract_modules::{LinkedFile, ModuleLinks};
use quench_runtime::staged::abstract_frame::{AbstractFrame, Slot};
use quench_runtime::staged::abstract_program::{solve_modules, solve_set};
use quench_runtime::staged::abstract_stage::{Abstract, Site};
use quench_runtime::staged::lifetime::{self, AllocationPlan};
use quench_runtime::staged::program_set::ProgramSet;
use quench_runtime::vm::native_code::NativeTarget;
use std::collections::HashMap;

const WORD: ir::Type = types::I64;
type Abi = (&'static str, &'static [ir::Type], &'static [ir::Type]);
/// The file whose symbols are the single-file image's own names: its root is `main`, and it registers the roots.
pub(super) const FIRST_FILE: u32 = 0;
/// The status a `main` of several files returns when every file's body returns zero.
const STATUS_OK: i64 = 0;

// The order of the support imports is the order of their declarations.
// Keep symbol, signature and declaration index together.
macro_rules! support_edges {
    ($($name:ident => $abi:expr),+ $(,)?) => {
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        #[repr(u32)]
        pub(super) enum Edge { $($name),+ }

        impl Edge {
            const ALL: &'static [Self] = &[$(Self::$name),+];

            fn row(self) -> Abi {
                const ROWS: &[Abi] = &[$($abi),+];
                ROWS[self as usize]
            }
        }
    };
}

support_edges! {
    LineInteger => ("quench_line_integer", &[types::I64], &[]),
    LineNumber => ("quench_line_number", &[types::F64], &[]),
    LineString => ("quench_line_string", &[WORD], &[]),
    LineSpace => ("quench_line_space", &[], &[]),
    LineEnd => ("quench_line_end", &[], &[]),
    ArgumentCount => ("quench_argument_count", &[], &[types::I32]),
    ArgumentString => ("quench_argument_string", &[types::F64], &[WORD]),
    StringsEqual => ("quench_strings_equal", &[WORD, WORD], &[types::I8]),
    StringNumber => ("quench_string_value_number", &[WORD], &[types::F64]),
    TextBegin => ("quench_text_begin", &[], &[]),
    TextString => ("quench_text_string_value", &[WORD], &[]),
    TextNumber => ("quench_text_number", &[types::F64], &[]),
    TextValue => ("quench_text_string", &[], &[WORD]),
    Allocate => ("quench_arena_allocate", &[WORD], &[WORD]),
    TimeValue => ("quench_time_value", &[], &[types::F64]),
    Sites => ("quench_sites", &[WORD, WORD], &[]),
}

/// The address of the image's data symbol.
pub(super) fn data_address(builder: &mut Builder<'_>, data: u32) -> ir::Value {
    use quench_layers::engine::NATIVE_DATA_NAMESPACE;
    let symbol = builder.user_symbol(ir::UserExternalName::new(NATIVE_DATA_NAMESPACE, data), true);
    quench_layers::engine::closed_code::data_address(builder, types::I64, symbol)
}

/// The symbol of `name` in file `file`: the first file keeps the single-file image's names, and each other file's is
/// suffixed by its index.
pub(super) fn symbol(file: u32, name: &str) -> String {
    match file {
        FIRST_FILE => name.to_owned(),
        _ => format!("{name}_f{file}"),
    }
}

/// What the whole image shares: its calling convention and frontend, its data objects, and whether it holds several
/// files, each of whose roots is a body `main` calls in initialization order.
pub(super) struct Image {
    call_conv: ir::CallConv,
    pub(super) frontend: ir::TargetFrontendConfig,
    /// The image's data objects (`statics`): each writable one is declared as a root.
    data: std::cell::RefCell<Data>,
    several: bool,
}

/// The image's one unit: the solve of its set of files, the storage and facts it proves, each reached function's
/// declaration, and the module cells every file's bindings are stored in.
pub(super) struct Unit<'a> {
    pub(super) image: &'a Image,
    /// The files of the image, numbered as one: every function is read through it by its global id.
    pub(super) set: &'a ProgramSet<'a>,
    /// Each file's root body, in initialization order: the entry's is last.
    pub(super) roots: Vec<u32>,
    /// Each global function's solve, `None` where the set does not reach it.
    pub(super) solved: Vec<Option<Solved>>,
    /// The solve's stage: its sites and store, which the closed rows read their facts from.
    pub(super) facts: std::cell::RefCell<Abstract>,
    /// Each reached body's declaration and signature, indexed by its global function id.
    pub(super) declared: Vec<Option<(u32, Signature)>>,
    /// The storage proved by the rows and the module cells' data object, if any.
    pub(super) storage: Storage,
    pub(super) cells: Option<RootedData>,
    /// The lifetime each site's records have, proven from the solve, indexed by site (`lifetime::plans`).
    pub(super) plans: Vec<AllocationPlan>,
    /// The data index of each `Lifetime::Static` site's record, declared at its first make.
    statics: std::cell::RefCell<HashMap<Site, u32>>,
}

impl Image {
    /// The ABI signature of an entry body: no parameters, and the process status returned.
    fn status_abi(&self) -> ir::Signature {
        let mut abi = ir::Signature::new(self.call_conv);
        abi.returns.push(AbiParam::new(types::I32));
        abi
    }

    /// The ABI signature of a reached function's `signature`: the entry is `main`, returning its status.
    pub(super) fn abi(&self, signature: &Signature) -> ir::Signature {
        let mut abi = ir::Signature::new(self.call_conv);
        abi.params = signature
            .params
            .iter()
            .map(|&ty| AbiParam::new(ty))
            .collect();
        abi.returns = signature
            .returns
            .iter()
            .map(|&ty| AbiParam::new(ty))
            .collect();
        abi
    }

    /// Import a support symbol in the function being defined.
    pub(super) fn call_edge(
        &self,
        builder: &mut Builder<'_>,
        edge: Edge,
        arguments: &[ir::Value],
    ) -> Vec<ir::Value> {
        let reference = import(builder, edge as u32, self.edge_abi(edge));
        quench_layers::engine::closed_code::call(builder, reference, arguments)
    }

    /// The ABI signature of `edge`.
    fn edge_abi(&self, edge: Edge) -> ir::Signature {
        let (_, params, returns) = edge.row();
        let mut abi = ir::Signature::new(self.call_conv);
        abi.params = params.iter().map(|&ty| AbiParam::new(ty)).collect();
        abi.returns = returns.iter().map(|&ty| AbiParam::new(ty)).collect();
        abi
    }
}

impl Unit<'_> {
    /// The solve's stage.
    pub(super) fn stage(&self) -> std::cell::Ref<'_, Abstract> {
        self.facts.borrow()
    }

    /// Whether global function `index` is a file's root: its body, which returns the process's status.
    pub(super) fn is_root(&self, index: u32) -> bool {
        self.roots.contains(&index)
    }

    /// The declared number of reached function `index`.
    pub(super) fn number(&self, index: u32) -> u32 {
        self.declared[index as usize].as_ref().expect("a reached function is declared").0
    }

    /// The name of global atom `atom`, as the set names it (`ProgramSet::names`).
    pub(super) fn atom_name(&self, atom: u32) -> &str {
        self.set.names().get(atom as usize).map_or("?", |name| &**name)
    }

    /// The data index of the static record of `site`, `bytes` long, declared at its first make: zeroed and a root,
    /// so the collector scans its words as the image's writable records.
    pub(super) fn static_record(&self, site: Site, bytes: usize) -> u32 {
        if let Some(&known) = self.statics.borrow().get(&site) {
            return known;
        }
        let name = format!("quench_site_{site}");
        let at = self.image.data.borrow_mut().rooted(name, vec![0; bytes]).index();
        self.statics.borrow_mut().insert(site, at);
        at
    }

    /// The data index of the string value of global text `text`, declared at its first read; `None` where the text is
    /// no string.
    pub(super) fn string_data(&self, text: u32) -> Option<u32> {
        let contents = self.set.text_of(text)?;
        Some(self.image.data.borrow_mut().string(text, contents))
    }
}

pub(super) fn import(builder: &mut Builder<'_>, declared: u32, abi: ir::Signature) -> ir::FuncRef {
    let signature = builder.import_signature(abi);
    builder.import_user_function(ir::UserExternalName::new(NATIVE_FUNCTION_NAMESPACE, declared), signature)
}

/// The one solve of every file of `set`. One file is entered at its body (`module_body`) as the once-run entry, so
/// its prefix facts (`Static` records, definite stores) hold; several are each entered at their root, with each import
/// read from its exporter's cell (`solve_modules`).
pub(super) fn solve(stage: &mut Abstract, set: &ProgramSet<'_>, roots: &[u32]) -> Vec<Option<Solved>> {
    if let &[entry] = roots {
        let registers = usize::from(set.record(entry).registers);
        let mut frame = AbstractFrame::new(registers, Slot::ANY);
        frame.slots.fill(Slot::ANY);
        return solve_set(stage, set, (entry, frame));
    }
    let files: Vec<u32> = (0..roots.len() as u32).collect();
    solve_modules(stage, set, &files)
}

/// The global id of each file's body: a CommonJS file's module body is the closure its wrapper makes and returns
/// (`module_body`); an ES module's is its root.
fn roots(set: &ProgramSet<'_>, files: usize) -> Vec<u32> {
    (0..files).map(|file| set.global(file, module_body(set.function(set.global(file, 0)).0))).collect()
}

/// The function that runs a CommonJS file's module body: the closure the wrapper's first instruction makes, when
/// the wrapper only returns it; else the root.
fn module_body(program: &ResidualProgram) -> u32 {
    use quench_runtime::staged::meaning_facts::made_closure_function;
    use quench_runtime::staged::row_facts::RowFacts;
    if program.kind == quench_runtime::bytecode::ProgramKind::Module {
        return 0;
    }
    let mut code = program.function(0).instructions();
    let Some(body) = code.next().and_then(made_closure_function) else {
        return 0;
    };
    let wrapper_only = code.all(|instruction| {
        let facts = RowFacts::of(instruction);
        facts.load_constant || facts.return_record
    });
    if wrapper_only { body } else { 0 }
}

/// The programs of `closed` numbered as one set, with each import bound to its exporter's cell (`ModuleLinks::of`).
fn program_set(closed: &Closed) -> Result<ProgramSet<'_>, Rule> {
    let programs: Vec<&ResidualProgram> = closed.files().iter().map(|file| &file.program).collect();
    let linked: Vec<LinkedFile> = closed.files().iter().map(|file| file.linked.clone()).collect();
    let links = ModuleLinks::of(&linked).map_err(|gap| Rule::Link(format!("{gap:?}")))?;
    let set = ProgramSet::new(programs).map_err(|error| Rule::Link(format!("{error:?}")))?;
    Ok(set.with_links(links))
}

/// The object of the image of `closed` for `target`, or why the projection refuses it.
pub(super) fn object(closed: &Closed, target: &NativeTarget) -> Result<Vec<u8>, ProgramRefusal> {
    let isa = quench_emit::jit_backend::relocatable_isa(target).map_err(Rule::Isa)?;
    let quick = quench_emit::jit_backend::relocatable_isa_level(target, CompileLevel::Quick).map_err(Rule::Isa)?;
    let entry = closed.entry();
    let image = Image {
        call_conv: isa.default_call_conv(),
        frontend: isa.frontend_config(),
        data: std::cell::RefCell::new(Data::new(&entry.path)),
        several: closed.files().len() > 1,
    };
    let set = program_set(closed)?;
    let mut stage = (entry.realm)(&entry.path);
    let roots = roots(&set, closed.files().len());
    let solved = solve(&mut stage, &set, &roots);
    import_stores(&stage)?;
    let storage = Storage::of(&stage, &solved).map_err(Rule::Storage)?;
    let placed = |site: u32, atom: u32| matches!(storage.place(&[site], atom), Ok(Some(_)));
    let plans = lifetime::plans(&set, &stage, &solved, &placed);
    let unit = Unit {
        image: &image,
        set: &set,
        roots,
        solved,
        facts: std::cell::RefCell::new(stage),
        declared: vec![None; set.function_count()],
        storage,
        cells: None,
        plans,
        statics: std::cell::RefCell::new(HashMap::new()),
    };
    let mut functions = edge_imports(&image);
    functions.extend(lower(unit)?);
    let data = image.data.into_inner().finish();
    emit_native_module_with_sites("quench_image", functions, data, isa, quick, None)
        .map_err(|error| ProgramRefusal::from(Rule::Emit(error)))
}

/// Declares and defines the image's one unit, then `main` of several files, which calls each root in order.
fn lower(mut unit: Unit<'_>) -> Result<Vec<NativeFunction>, ProgramRefusal> {
    let reached = declare(&mut unit)?;
    let mut functions = define(&unit, &reached)?;
    if unit.image.several {
        let number = Edge::ALL.len() as u32 + reached.len() as u32;
        let bodies: Vec<u32> = unit.roots.iter().map(|&root| unit.number(root)).collect();
        functions.push(main_definition(unit.image, number, &bodies));
    }
    Ok(functions)
}

/// Fix storage layouts and the ABI of every reached function before emitting any body. A function whose signature
/// refuses is recorded and the others are still declared.
fn declare(unit: &mut Unit<'_>) -> Result<Vec<u32>, ProgramRefusal> {
    if let Some(bytes) = unit.storage.cell_bytes() {
        let cells = unit.image.data.borrow_mut().rooted("quench_module_slots".to_owned(), bytes);
        unit.cells = Some(cells);
    }
    let reached: Vec<u32> = (0..unit.solved.len() as u32)
        .filter(|&index| unit.solved[index as usize].is_some())
        .collect();
    let mut refusals = Vec::new();
    for (order, &index) in reached.iter().enumerate() {
        match function::signature(unit, index) {
            Ok(signature) => {
                let number = Edge::ALL.len() as u32 + order as u32;
                unit.declared[index as usize] = Some((number, signature));
            }
            Err(refused) => refusals.push(refuse(unit, index, refused)),
        }
    }
    match refusals.is_empty() {
        true => Ok(reached),
        false => Err(ProgramRefusal::Functions(refusals)),
    }
}

/// The support imports every image declares, in declaration order.
fn edge_imports(image: &Image) -> Vec<NativeFunction> {
    Edge::ALL
        .iter()
        .map(|&edge| NativeFunction::Import {
            name: edge.row().0.to_owned(),
            signature: image.edge_abi(edge),
        })
        .collect()
}

/// Define each reached function by its rows; a function whose rows refuse is recorded and the others still defined.
fn define(unit: &Unit<'_>, reached: &[u32]) -> Result<Vec<NativeFunction>, ProgramRefusal> {
    let mut functions = Vec::new();
    let mut builder_context = FunctionBuilderContext::new();
    let mut refusals = Vec::new();
    for &index in reached {
        match function::define(unit, &mut builder_context, index) {
            Ok(defined) => functions.push(NativeFunction::Definition {
                name: function_symbol(unit, index),
                function: defined,
                temperature: temperature::of(&unit.stage(), index),
            }),
            Err(refused) => {
                builder_context = FunctionBuilderContext::new();
                refusals.push(refuse(unit, index, refused));
            }
        }
    }
    match refusals.is_empty() {
        true => Ok(functions),
        false => Err(ProgramRefusal::Functions(refusals)),
    }
}

/// A file whose solve stores one of its import bindings refuses: an import is never stored, a TypeError at run time.
/// A read of one is an ordinary read of its exporter's cell, which the solve binds.
fn import_stores(stage: &Abstract) -> Result<(), ProgramRefusal> {
    match stage.import_access() == Some(ImportAccess::Stored) {
        true => Err(Rule::Link("a store to an import binding: a TypeError at run time".to_owned()).into()),
        false => Ok(()),
    }
}

/// `main` of several files: each root's body in initialization order, returning the first non-zero status, else zero.
fn main_definition(image: &Image, number: u32, bodies: &[u32]) -> NativeFunction {
    let name = ir::UserFuncName::user(NATIVE_FUNCTION_NAMESPACE, number);
    let mut function = ir::Function::with_name_signature(name, image.status_abi());
    let mut context = FunctionBuilderContext::new();
    let mut builder = Builder::new(&mut function, &mut context);
    let entry = builder.create_block();
    builder.switch_to_block(entry);
    // The shared status exit: a body's non-zero status is the rare path, so the exit is cold.
    let exit = code::cold_block(&mut builder);
    let status = builder.append_block_param(exit, types::I32);
    for &body in bodies {
        run_body(&mut builder, image, body, exit);
    }
    let zero = code::constant(&mut builder, types::I32, STATUS_OK);
    code::jump(&mut builder, exit, &[zero]);
    builder.switch_to_block(exit);
    code::ret(&mut builder, &[status]);
    builder.seal_all_blocks();
    builder.finalize(image.frontend);
    NativeFunction::Definition {
        name: "main".to_owned(),
        function,
        temperature: Temperature::Once,
    }
}

/// Calls the body declared as `number`, and leaves `main` at `exit` with its status where that is non-zero.
fn run_body(builder: &mut Builder<'_>, image: &Image, number: u32, exit: ir::Block) {
    let reference = import(builder, number, image.status_abi());
    let status = code::call(builder, reference, &[])[0];
    let next = builder.create_block();
    code::branch_with(builder, status, (exit, &[status]), next);
    builder.switch_to_block(next);
}

/// A reached function's symbol: `main` for the only file's root, `quench_body` of its file for a root of several files,
/// or else its file-local index under its file's symbol.
fn function_symbol(unit: &Unit<'_>, index: u32) -> String {
    let file = unit.set.file(index) as u32;
    let (_, local) = unit.set.function(index);
    match (unit.is_root(index), unit.image.several) {
        (true, false) => "main".to_owned(),
        (true, true) => symbol(file, "quench_body"),
        (false, _) => symbol(file, &format!("quench_function_{local}")),
    }
}

/// The refusal of reached function `index`, named by its source name or else its inferred one.
fn refuse(unit: &Unit<'_>, index: u32, refused: Refused) -> FunctionRefusal {
    FunctionRefusal {
        function: index,
        name: function_name(unit, index),
        pc: refused.pc,
        reason: refused.reason,
    }
}

/// The source name of reached function `index` (or else its inferred one), read from its own file's atoms.
fn function_name(unit: &Unit<'_>, index: u32) -> Option<String> {
    let source = unit.solved[index as usize].as_ref().expect("reached body").source;
    let (program, local) = unit.set.function(source);
    let function = program.function(local as usize);
    function
        .name
        .or(function.inferred_name)
        .and_then(|atom| program.atoms.get(atom as usize))
        .map(ToString::to_string)
}
