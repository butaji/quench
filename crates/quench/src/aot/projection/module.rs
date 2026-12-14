//! The program's object: the image's shared state (`Image`: the calling convention, the data objects and the support
//! edges every function imports) and each file's own (`FileUnit`: its one solve, storage, facts and module cells).
//! Each reached function of a file is declared with the signature its facts name, then defined by its rows
//! (`function`).
use super::function::{self, Signature};
use super::refusal::{FunctionRefusal, ProgramRefusal, Refused, Rule};
use super::temperature::Temperature;
use quench_emit::jit_backend::CompileLevel;
use quench_layers::engine::closed::Storage;
use quench_layers::engine::closed_code::frontend::{Builder, FunctionBuilderContext};
use quench_layers::engine::closed_code::ir::{self, AbiParam, types};
use super::statics::{Data, RootedData};
use quench_layers::engine::{NativeFunction, emit_native_module_with_sites};
use quench_runtime::ResidualProgram;
use quench_runtime::bytecode::Constant;
use quench_runtime::staged::abstract_flow::Solved;
use quench_runtime::staged::abstract_frame::{AbstractFrame, Slot};
use quench_runtime::staged::abstract_program;
use quench_runtime::staged::abstract_stage::{Abstract, Site};
use quench_runtime::staged::lifetime::{self, AllocationPlan};
use quench_runtime::staged::{self, DecodeContext};
use std::collections::HashMap;
use quench_runtime::vm::native_code::NativeTarget;

const WORD: ir::Type = types::I64;
type Abi = (&'static str, &'static [ir::Type], &'static [ir::Type]);
/// The file whose symbols are the single-file image's own names.
const FIRST_FILE: u32 = 0;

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

/// What the whole image shares: its calling convention and frontend, its data objects, and the support edges every
/// function imports.
pub(super) struct Image {
    call_conv: ir::CallConv,
    pub(super) frontend: ir::TargetFrontendConfig,
    /// The image's data objects (`statics`): each writable one is declared as a root.
    data: std::cell::RefCell<Data>,
}

/// One file of the image: its closed program's one solve, the storage and facts it proves, the functions it reaches
/// with their declarations, and its module cells.
pub(super) struct FileUnit<'a> {
    pub(super) image: &'a Image,
    /// The file's index in the image; the first file's symbols are the single-file image's own.
    pub(super) file: u32,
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
    use quench_layers::engine::NATIVE_FUNCTION_NAMESPACE;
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

/// No assumptions about the receiver or arguments supplied from outside the program.
pub(super) fn solve(
    stage: &mut Abstract,
    program: &ResidualProgram,
    context: DecodeContext<'_>,
) -> (u32, Vec<Option<Solved>>) {
    let entry = module_body(program);
    let mut frame = AbstractFrame::new(
        usize::from(program.lowered_function(entry as usize).registers),
        Slot::ANY,
    );
    frame.slots.fill(Slot::ANY);
    (entry, abstract_program::project(stage, program, context, (entry, frame)))
}

/// The object of `program` for `target`, or why the projection refuses it.
pub(super) fn object(
    program: &ResidualProgram,
    target: &NativeTarget,
    entry_path: &str,
    stage: Abstract,
) -> Result<Vec<u8>, ProgramRefusal> {
    let isa = quench_emit::jit_backend::relocatable_isa(target).map_err(Rule::Isa)?;
    let quick = quench_emit::jit_backend::relocatable_isa_level(target, CompileLevel::Quick).map_err(Rule::Isa)?;
    let constants = |index| staged::Constant::from_pool(program, index);
    let context = DecodeContext {
        constant_at: Some(&constants),
        ..DecodeContext::of(program)
    };
    let image = Image {
        call_conv: isa.default_call_conv(),
        frontend: isa.frontend_config(),
        data: std::cell::RefCell::new(Data::new(entry_path)),
    };
    let functions = file_functions(&image, program, context, stage)?;
    let data = image.data.into_inner().finish();
    emit_native_module_with_sites("quench_image", functions, data, isa, quick, None)
        .map_err(|error| ProgramRefusal::from(Rule::Emit(error)))
}

/// The functions of the first file: its one solve, each reached function declared, then defined by its rows.
fn file_functions(
    image: &Image,
    program: &ResidualProgram,
    context: DecodeContext<'_>,
    mut stage: Abstract,
) -> Result<Vec<NativeFunction>, ProgramRefusal> {
    let (entry, solved) = solve(&mut stage, program, context);
    let storage = Storage::of(&stage, &solved).map_err(Rule::Storage)?;
    let placed = |site: u32, atom: u32| matches!(storage.place(&[site], atom), Ok(Some(_)));
    let plans = lifetime::plans(program, &stage, &solved, &placed);
    let mut unit = FileUnit {
        image,
        file: FIRST_FILE,
        base: 0,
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
    let reached = declare(&mut unit)?;
    let functions = define(&unit, &reached)?;
    Ok(functions)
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

/// Define each reached function by its rows; a function whose rows refuse is recorded and the others still defined.
fn define(unit: &FileUnit<'_>, reached: &[u32]) -> Result<Vec<NativeFunction>, ProgramRefusal> {
    let mut functions: Vec<NativeFunction> = Edge::ALL
        .iter()
        .map(|&edge| NativeFunction::Import {
            name: edge.row().0.to_owned(),
            signature: unit.image.edge_abi(edge),
        })
        .collect();
    let mut builder_context = FunctionBuilderContext::new();
    let mut refusals = Vec::new();
    for &index in reached {
        match function::define(unit, &mut builder_context, index) {
            Ok(defined) => functions.push(NativeFunction::Definition {
                name: function_symbol(unit, index),
                function: defined,
                level: Temperature::of(&unit.stage(), index).level(),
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

/// A reached function's symbol: `main` for the first file's entry, else its index under its file's symbol.
fn function_symbol(unit: &FileUnit<'_>, index: u32) -> String {
    match unit.file == FIRST_FILE && index == unit.entry {
        true => "main".to_owned(),
        false => symbol(unit.file, &format!("quench_function_{index}")),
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
