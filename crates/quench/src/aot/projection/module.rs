//! The program's object: the image's shared state (`Image`: the calling convention, the data objects and the support
//! edges every function imports) and each file's own (`FileUnit`: its one solve, storage, facts and module cells).
//! Each reached function of a file is declared with the signature its facts name, then defined by its rows
//! (`function`).
use super::function::{self, Signature};
use super::refusal::{FunctionRefusal, ProgramRefusal, Refused, Rule};
use super::temperature;
use quench_emit::jit_backend::CompileLevel;
use quench_layers::engine::closed::Storage;
use quench_layers::engine::closed_code as code;
use quench_layers::engine::closed_code::frontend::{Builder, FunctionBuilderContext};
use quench_layers::engine::closed_code::ir::{self, AbiParam, types};
use super::statics::{Data, RootedData};
use quench_layers::engine::{NATIVE_FUNCTION_NAMESPACE, NativeFunction, Temperature, emit_native_module_with_sites};
use quench_runtime::ResidualProgram;
use quench_runtime::bytecode::Constant;
use quench_runtime::staged::abstract_bindings::ImportAccess;
use quench_runtime::staged::abstract_flow::Solved;
use quench_runtime::staged::abstract_frame::{AbstractFrame, Slot};
use quench_runtime::staged::abstract_modules::{ExportedCells, LinkedFile, ModuleLinks, ModuleSeed, seeds_from};
use quench_runtime::staged::abstract_program;
use quench_runtime::staged::abstract_stage::{Abstract, Site};
use quench_runtime::staged::lifetime::{self, AllocationPlan};
use quench_runtime::staged::{self, DecodeContext};
use std::collections::HashMap;
use quench_runtime::vm::native_code::NativeTarget;

const WORD: ir::Type = types::I64;
type Abi = (&'static str, &'static [ir::Type], &'static [ir::Type]);
/// The file whose symbols are the single-file image's own names: its entry is `main`, and it registers the roots.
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

/// One file of the image, in initialization order: its program, the stage its solve runs on, and its linking inputs
/// (`LinkedFile`; empty for a file with no imports, and for the only file of an image).
pub(super) struct FileInput<'a> {
    pub(super) program: &'a ResidualProgram,
    pub(super) stage: Abstract,
    pub(super) linked: LinkedFile,
}

/// The module cells of a lowered file, kept for the files that import them: the data object holding the cells, and the
/// storage that places each slot in it (`Storage::cell_place`).
pub(super) struct LoweredCells {
    pub(super) cells: Option<RootedData>,
    pub(super) storage: Storage,
}

/// What the whole image shares: its calling convention and frontend, its data objects, the functions declared so far
/// across its files, the module cells of the files lowered so far (in initialization order), and whether it holds
/// several files.
pub(super) struct Image {
    call_conv: ir::CallConv,
    pub(super) frontend: ir::TargetFrontendConfig,
    /// The image's data objects (`statics`): each writable one is declared as a root.
    data: std::cell::RefCell<Data>,
    /// The functions declared so far over the image's files: the next file's `base`.
    functions: std::cell::Cell<u32>,
    /// The module cells of each file lowered so far, by file index: an importer reads its exporter's cell here.
    pub(super) lowered: std::cell::RefCell<Vec<LoweredCells>>,
    /// Several files: each file's entry is its `quench_body`, and `main` calls them in initialization order.
    several: bool,
}

/// One file of the image: its closed program's one solve, the storage and facts it proves, the functions it reaches
/// with their declarations, and its module cells.
pub(super) struct FileUnit<'a> {
    pub(super) image: &'a Image,
    /// The file's index in the image; the first file's symbols are the single-file image's own.
    pub(super) file: u32,
    /// The exporter cell of each import slot of the image's files (`ModuleLinks::cell`).
    pub(super) links: &'a ModuleLinks,
    /// The global index of the file's first reached function, its entry in the image's function offsets.
    base: u32,
    pub(super) program: &'a ResidualProgram,
    pub(super) solved: Vec<Option<Solved>>,
    /// The solve's stage: its sites and store, which the closed rows read their facts from.
    pub(super) facts: std::cell::RefCell<Abstract>,
    /// Each reached body’s declaration and signature, indexed by its residual call target.
    pub(super) declared: Vec<Option<(u32, Signature)>>,
    pub(super) entry: u32,
    pub(super) context: DecodeContext<'a>,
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

impl FileUnit<'_> {
    /// The solve's stage.
    pub(super) fn stage(&self) -> std::cell::Ref<'_, Abstract> {
        self.facts.borrow()
    }

    /// The data index of the static record of `site`, `bytes` long, declared at its first make: zeroed and a root,
    /// so the collector scans its words as the image's writable records.
    pub(super) fn static_record(&self, site: Site, bytes: usize) -> u32 {
        if let Some(&known) = self.statics.borrow().get(&site) {
            return known;
        }
        let name = symbol(self.file, &format!("quench_site_{site}"));
        let at = self.image.data.borrow_mut().rooted(name, vec![0; bytes]).index();
        self.statics.borrow_mut().insert(site, at);
        at
    }

    /// The data index of string constant `index` as a string value, declared at its first read; `None` where the
    /// constant is no string.
    pub(super) fn string_data(&self, index: usize) -> Option<u32> {
        let Some(Constant::String(text)) = self.program.constants.get(index) else {
            return None;
        };
        Some(self.image.data.borrow_mut().string(self.file, index, text))
    }
}

pub(super) fn import(builder: &mut Builder<'_>, declared: u32, abi: ir::Signature) -> ir::FuncRef {
    let signature = builder.import_signature(abi);
    builder.import_user_function(ir::UserExternalName::new(NATIVE_FUNCTION_NAMESPACE, declared), signature)
}

/// The function a CommonJS wrapper's program makes and returns as its module body
/// (`commonjs::WRAPPER_PREFIX`); a program no wrapper made is its own body.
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
    if code.all(|instruction| {
        let facts = RowFacts::of(instruction);
        facts.load_constant || facts.return_record
    }) {
        body
    } else {
        0
    }
}

/// No assumptions about the receiver or arguments supplied from outside the program. The module environment starts
/// as `seeds` says: none for a file with no imports. The module cells of `exports` are released at the body's end, and
/// their final values come back as the file's `ExportedCells`.
pub(super) fn solve(
    stage: &mut Abstract,
    program: &ResidualProgram,
    context: DecodeContext<'_>,
    seeds: &[ModuleSeed],
    exports: &[u16],
) -> (u32, Vec<Option<Solved>>, ExportedCells) {
    let entry = module_body(program);
    let mut frame = AbstractFrame::new(
        usize::from(program.lowered_function(entry as usize).registers),
        Slot::ANY,
    );
    frame.slots.fill(Slot::ANY);
    let (solved, cells) =
        abstract_program::project_exporting(stage, program, context, (entry, frame), seeds, exports);
    (entry, solved, ExportedCells { cells })
}

/// The object of the image of `files` (in initialization order, the entry last) for `target`, or why the projection
/// refuses it.
pub(super) fn object(
    files: Vec<FileInput<'_>>,
    target: &NativeTarget,
    entry_path: &str,
) -> Result<Vec<u8>, ProgramRefusal> {
    let isa = quench_emit::jit_backend::relocatable_isa(target).map_err(Rule::Isa)?;
    let several = files.len() > 1;
    let quick = quench_emit::jit_backend::relocatable_isa_level(target, CompileLevel::Quick).map_err(Rule::Isa)?;
    let image = Image {
        call_conv: isa.default_call_conv(),
        frontend: isa.frontend_config(),
        data: std::cell::RefCell::new(Data::new(entry_path)),
        functions: std::cell::Cell::new(0),
        lowered: std::cell::RefCell::new(Vec::new()),
        several,
    };
    let mut functions = edge_imports(&image);
    // A link gap leaves every import linked to its own file, which is not lowered yet: a read of one
    // refuses (`function::import_plan`).
    let linked: Vec<LinkedFile> = files.iter().map(|input| input.linked.clone()).collect();
    let links = ModuleLinks::of(&linked).unwrap_or_default();
    let mut entries = Vec::with_capacity(files.len());
    let mut exporters = Vec::with_capacity(files.len());
    for (file, input) in (0u32..).zip(files) {
        let (defined, entry, cells) = file_functions(&image, file, input, &links, &exporters)?;
        functions.extend(defined);
        entries.push(entry);
        exporters.push(cells);
    }
    if several {
        functions.push(main_definition(&image, &entries));
    }
    let data = image.data.into_inner().finish();
    emit_native_module_with_sites("quench_image", functions, data, isa, quick, None)
        .map_err(|error| ProgramRefusal::from(Rule::Emit(error)))
}

/// The functions of file `file`: its one solve, each reached function declared, then defined by its rows. Its
/// functions are numbered after the image's so far (`Image::functions`). Returns them with its entry's number and its
/// exported cells. `exporters` holds the cells of the files before it, which are solved first.
fn file_functions(
    image: &Image,
    file: u32,
    input: FileInput<'_>,
    links: &ModuleLinks,
    exporters: &[ExportedCells],
) -> Result<(Vec<NativeFunction>, u32, ExportedCells), ProgramRefusal> {
    let FileInput { program, mut stage, linked } = input;
    let constants = |index| staged::Constant::from_pool(program, index);
    let context = DecodeContext {
        constant_at: Some(&constants),
        ..DecodeContext::of(program)
    };
    let seeds = seeds_from(&linked, file, links, exporters);
    let exports: Vec<u16> = linked.exports.iter().map(|(_, slot)| *slot).collect();
    let (entry, solved, cells) = solve(&mut stage, program, context, &seeds, &exports);
    import_stores(&stage)?;
    let storage = Storage::of(&stage, &solved).map_err(Rule::Storage)?;
    let placed = |site: u32, atom: u32| matches!(storage.place(&[site], atom), Ok(Some(_)));
    let plans = lifetime::plans(program, &stage, &solved, &placed);
    let mut unit = FileUnit {
        image,
        file,
        links,
        base: image.functions.get(),
        program,
        declared: vec![None; solved.len()],
        solved,
        facts: std::cell::RefCell::new(stage),
        entry,
        context,
        storage,
        cells: None,
        plans,
        statics: std::cell::RefCell::new(HashMap::new()),
    };
    let (functions, number) = lower_unit(image, unit)?;
    Ok((functions, number, cells))
}

/// Declares and defines a file's unit, numbers its functions after the image's, and keeps its module cells for the
/// files that import them. Returns its functions and its entry's number.
fn lower_unit(image: &Image, mut unit: FileUnit<'_>) -> Result<(Vec<NativeFunction>, u32), ProgramRefusal> {
    let reached = declare(&mut unit)?;
    let functions = define(&unit, &reached)?;
    image.functions.set(unit.base + reached.len() as u32);
    let number = unit.declared[unit.entry as usize].as_ref().expect("the entry is reached").0;
    let FileUnit { cells, storage, .. } = unit;
    image.lowered.borrow_mut().push(LoweredCells { cells, storage });
    Ok((functions, number))
}

/// Fix storage layouts and the ABI of every reached function before emitting any body. A function whose signature
/// refuses is recorded and the others are still declared.
fn declare(unit: &mut FileUnit<'_>) -> Result<Vec<u32>, ProgramRefusal> {
    if let Some(bytes) = unit.storage.cell_bytes() {
        let cells = unit.image.data.borrow_mut().rooted(symbol(unit.file, "quench_module_slots"), bytes);
        unit.cells = Some(cells);
    }
    let reached: Vec<u32> = (0..unit.solved.len() as u32)
        .filter(|&index| unit.solved[index as usize].is_some())
        .collect();
    let mut refusals = Vec::new();
    for (order, &index) in reached.iter().enumerate() {
        match function::signature(unit, index) {
            Ok(signature) => {
                let number = Edge::ALL.len() as u32 + unit.base + order as u32;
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
fn define(unit: &FileUnit<'_>, reached: &[u32]) -> Result<Vec<NativeFunction>, ProgramRefusal> {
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
/// A read of one is lowered as a load of its exporter's cell (`function::import_plan`).
fn import_stores(stage: &Abstract) -> Result<(), ProgramRefusal> {
    match stage.import_access() == Some(ImportAccess::Stored) {
        true => Err(Rule::Link("a store to an import binding: a TypeError at run time".to_owned()).into()),
        false => Ok(()),
    }
}

/// `main` of several files: each file's entry body in initialization order, returning the first non-zero status,
/// else zero.
fn main_definition(image: &Image, bodies: &[u32]) -> NativeFunction {
    let number = Edge::ALL.len() as u32 + image.functions.get();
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

/// Calls the entry body declared as `number`, and leaves `main` at `exit` with its status where that is non-zero.
fn run_body(builder: &mut Builder<'_>, image: &Image, number: u32, exit: ir::Block) {
    let reference = import(builder, number, image.status_abi());
    let status = code::call(builder, reference, &[])[0];
    let next = builder.create_block();
    code::branch_with(builder, status, (exit, &[status]), next);
    builder.switch_to_block(next);
}

/// A reached function's symbol: the entry's (`main` for the only file, else its file's `quench_body`), or else its
/// index under its file's symbol.
fn function_symbol(unit: &FileUnit<'_>, index: u32) -> String {
    match (index == unit.entry, unit.image.several) {
        (true, false) => "main".to_owned(),
        (true, true) => symbol(unit.file, "quench_body"),
        (false, _) => symbol(unit.file, &format!("quench_function_{index}")),
    }
}

/// The refusal of reached function `index`, named by its source name or else its inferred one.
fn refuse(unit: &FileUnit<'_>, index: u32, refused: Refused) -> FunctionRefusal {
    FunctionRefusal {
        function: index,
        name: function_name(unit, index),
        pc: refused.pc,
        reason: refused.reason,
    }
}

fn function_name(unit: &FileUnit<'_>, index: u32) -> Option<String> {
    let program = unit.program;
    let source = unit.solved[index as usize].as_ref().expect("reached body").source;
    let function = program.function(source as usize);
    function
        .name
        .or(function.inferred_name)
        .and_then(|atom| program.atoms.get(atom as usize))
        .map(ToString::to_string)
}
