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
use quench_runtime::staged::abstract_modules::{LinkedFile, ModuleLinks};
use quench_runtime::staged::host_edges;
use quench_runtime::staged::closed_world::{self, ClosedWorld};
use quench_runtime::staged::lifetime::StaticProof;
use quench_runtime::staged::program_set::{ProgramSet, TextId};
use quench_runtime::staged::proofs::Site;
use quench_runtime::staged::thrown::Caught;
use quench_runtime::vm::native_code::NativeTarget;
use std::collections::HashMap;

const WORD: ir::Type = types::I64;
type Abi = (&'static str, &'static [ir::Type], &'static [ir::Type]);
/// The file whose symbols are the single-file image's own names: its root is `main`, and it registers the roots.
pub(super) const FIRST_FILE: u32 = 0;
/// The status a `main` of several files returns when every file's body returns zero.
const STATUS_OK: i64 = 0;

// The order of the support imports is the order of their declarations. Each row names the import's symbol, its ABI, and
// what it may throw out of itself (`host_edges`): an import that throws nothing is called plain, and one that may throw
// is called under its handler (`ImageCalls::call_edge_at`), with its throws the solve's exits.
macro_rules! support_edges {
    ($($name:ident => ($symbol:expr, $params:expr, $returns:expr, $throws:expr)),+ $(,)?) => {
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        #[repr(u32)]
        pub(super) enum Edge { $($name),+ }

        impl Edge {
            const ALL: &'static [Self] = &[$(Self::$name),+];

            fn row(self) -> Abi {
                const ROWS: &[Abi] = &[$(($symbol, $params, $returns)),+];
                ROWS[self as usize]
            }

            /// What the import may throw out of itself, declared by its family (`quench_runtime::staged::host_edges`).
            fn throws(self) -> Caught {
                const THROWS: &[Caught] = &[$($throws),+];
                THROWS[self as usize]
            }
        }
    };
}

support_edges! {
    LineInteger => ("quench_line_integer", &[types::I64], &[], host_edges::LINE),
    LineNumber => ("quench_line_number", &[types::F64], &[], host_edges::LINE),
    LineString => ("quench_line_string", &[WORD], &[], host_edges::LINE),
    LineSpace => ("quench_line_space", &[], &[], host_edges::LINE),
    LineEnd => ("quench_line_end", &[], &[], host_edges::LINE),
    ArgumentCount => ("quench_argument_count", &[], &[types::I32], host_edges::INPUT),
    ArgumentString => ("quench_argument_string", &[types::F64], &[WORD], host_edges::INPUT),
    StringsEqual => ("quench_strings_equal", &[WORD, WORD], &[types::I8], host_edges::TEXT),
    StringNumber => ("quench_string_value_number", &[WORD], &[types::F64], host_edges::TEXT),
    TextBegin => ("quench_text_begin", &[], &[], host_edges::TEXT),
    TextString => ("quench_text_string_value", &[WORD], &[], host_edges::TEXT),
    TextNumber => ("quench_text_number", &[types::F64], &[], host_edges::TEXT),
    TextValue => ("quench_text_string", &[], &[WORD], host_edges::TEXT),
    Allocate => ("quench_arena_allocate", &[WORD], &[WORD], host_edges::ALLOCATE),
    TimeValue => ("quench_time_value", &[], &[types::F64], host_edges::CLOCK),
    Sites => ("quench_sites", &[WORD, WORD], &[], host_edges::IMAGE),
    Throw => ("quench_throw", &[WORD, types::I32], &[], host_edges::THROW),
    // Raises the TypeError of a call edge's failed test (`EdgeTest::WordIn`, `EdgeTest::Never`): it never returns.
    TypeError => ("quench_type_error", &[], &[], host_edges::TYPE_ERROR),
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

/// The image's one unit: the closed solve of its set of files (its facts, reached bodies, placements and storage), the
/// storage laid out from it, each reached function's declaration, and the module cells every file's bindings are stored in.
pub(super) struct Unit<'a> {
    pub(super) image: &'a Image,
    /// The files of the image, numbered as one: every function is read through it by its global id.
    pub(super) set: &'a ProgramSet<'a>,
    /// Each file's root body, in initialization order: the entry's is last.
    pub(super) roots: Vec<u32>,
    /// The sealed solve: every answer the closed rows read about the program, by function, row, cell or site.
    pub(super) world: ClosedWorld,
    /// Each reached body's declaration and signature, indexed by its global function id.
    pub(super) declared: Vec<Option<(u32, Signature)>>,
    /// The storage proved by the rows and the module cells' data object, if any.
    pub(super) storage: Storage,
    pub(super) cells: Option<RootedData>,
    /// The data index of each `Placed::Static` site's record, declared at its first make.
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

    /// `call_edge`, under the handler `handler` where the row lies in a try and the edge may throw (`Edge::throws`): the
    /// edge's throw resumes there. An edge that throws nothing is called plain.
    pub(super) fn call_edge_at(
        &self,
        builder: &mut Builder<'_>,
        edge: Edge,
        arguments: &[ir::Value],
        handler: Option<ir::Block>,
    ) -> Vec<ir::Value> {
        let Some(handler) = handler.filter(|_| !edge.throws().is_empty()) else {
            return self.call_edge(builder, edge, arguments);
        };
        let reference = import(builder, edge as u32, self.edge_abi(edge));
        quench_layers::engine::closed_code::call_protected(builder, reference, arguments, handler)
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
    pub(super) fn static_record(&self, proof: &StaticProof, bytes: usize) -> u32 {
        let site = proof.site();
        if let Some(&known) = self.statics.borrow().get(&site) {
            return known;
        }
        let at = self.image.data.borrow_mut().pinned(proof, vec![0; bytes]);
        self.statics.borrow_mut().insert(site, at);
        at
    }

    /// The data index of the string value of global text `text`, declared at its first read; `None` where the text is
    /// no string.
    pub(super) fn string_data(&self, text: TextId) -> Option<u32> {
        let contents = self.set.text_of(text)?;
        Some(self.image.data.borrow_mut().string(text.index(), contents))
    }
}

pub(super) fn import(builder: &mut Builder<'_>, declared: u32, abi: ir::Signature) -> ir::FuncRef {
    let signature = builder.import_signature(abi);
    builder.import_user_function(ir::UserExternalName::new(NATIVE_FUNCTION_NAMESPACE, declared), signature)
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
    let roots = roots(&set, closed.files().len());
    let world = closed_world::solve((entry.realm)(&entry.path), &set, &roots).map_err(Rule::Storage)?;
    import_stores(&world)?;
    let storage = Storage::of(world.storage());
    let unit = Unit {
        image: &image,
        set: &set,
        roots,
        world,
        declared: vec![None; set.function_count()],
        storage,
        cells: None,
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
    let reached: Vec<u32> = (0..unit.set.function_count() as u32)
        .filter(|&index| unit.world.reached(index))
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
                temperature: temperature_of(unit, index),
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
fn import_stores(world: &ClosedWorld) -> Result<(), ProgramRefusal> {
    match world.proven(|proofs| proofs.stored_import()) {
        Some(_) => Err(Rule::Link("a store to an import binding: a TypeError at run time".to_owned()).into()),
        None => Ok(()),
    }
}

/// The temperature the solve proves of body `index` (`Proofs::frequency`).
fn temperature_of(unit: &Unit<'_>, index: u32) -> Temperature {
    unit.world.proven(|proofs| temperature::of(proofs, index))
}

/// `main` of several files: each root's body in initialization order, then status zero. A root's body returns status
/// zero on every run (`Definer::ret` returns the constant of a root), so `main` reads no status and tests none.
fn main_definition(image: &Image, number: u32, bodies: &[u32]) -> NativeFunction {
    let name = ir::UserFuncName::user(NATIVE_FUNCTION_NAMESPACE, number);
    let mut function = ir::Function::with_name_signature(name, image.status_abi());
    let mut context = FunctionBuilderContext::new();
    let mut builder = Builder::new(&mut function, &mut context);
    let entry = builder.create_block();
    builder.switch_to_block(entry);
    for &body in bodies {
        run_body(&mut builder, image, body);
    }
    let zero = code::constant(&mut builder, types::I32, STATUS_OK);
    code::ret(&mut builder, &[zero]);
    builder.seal_all_blocks();
    builder.finalize(image.frontend);
    NativeFunction::Definition {
        name: "main".to_owned(),
        function,
        temperature: Temperature::Once,
    }
}

/// Calls the root body declared as `number`. Its status is zero on every run, so the call's result is not read.
fn run_body(builder: &mut Builder<'_>, image: &Image, number: u32) {
    let reference = import(builder, number, image.status_abi());
    code::call(builder, reference, &[]);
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
    let source = unit.world.proven(|proofs| proofs.source_of(index)).expect("reached body");
    let (program, local) = unit.set.function(source);
    let function = program.function(local as usize);
    function
        .name
        .or(function.inferred_name)
        .and_then(|atom| program.atoms.get(atom as usize))
        .map(ToString::to_string)
}
