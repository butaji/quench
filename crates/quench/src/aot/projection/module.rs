//! The program's object: the one solve of the closed program, each function it reaches declared with the
//! signature its facts name, then each defined by its rows (`function`), the support object's edges imported.
use super::function::{self, Signature};
use super::refusal::{FunctionRefusal, ProgramRefusal, Refused, Rule};
use quench_layers::engine::closed::Storage;
use quench_layers::engine::closed_code::frontend::{Builder, FunctionBuilderContext};
use quench_layers::engine::closed_code::ir::{self, AbiParam, types};
use quench_layers::engine::{NativeData, NativeDataAddress, NativeFunction, emit_native_module_with_sites};
use quench_runtime::ResidualProgram;
use quench_runtime::bytecode::Constant;
use quench_runtime::staged::abstract_flow::Solved;
use quench_runtime::staged::abstract_frame::{AbstractFrame, Slot};
use quench_runtime::staged::abstract_program;
use quench_runtime::staged::abstract_stage::{Abstract, Site};
use quench_runtime::staged::lifetime::{self, AllocationPlan};
use quench_runtime::staged::value_encoding::ValueLayout;
use quench_runtime::staged::{self, DecodeContext};
use std::collections::HashMap;
use quench_runtime::vm::native_code::NativeTarget;

const WORD: ir::Type = types::I64;
type Abi = (&'static str, &'static [ir::Type], &'static [ir::Type]);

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

/// The data symbol of the entry's path, a string value: `process.argv[1]`.
pub(super) const ENTRY_PATH: &str = "quench_entry_path";
/// The data index of the root table, the record `roots_record` makes second (after the entry's path).
pub(super) const ROOTS: u32 = 1;
/// A word's bytes: the root table's count and each range's start and end.
const WORD_BYTES: usize = std::mem::size_of::<u64>();
/// Words of a root range in the root table: its start and its end.
const RANGE_WORDS: usize = 2;

/// The root table's record, placeholder bytes until `finish_roots` fills it with every writable record.
fn roots_record() -> NativeData {
    word_data("quench_roots".to_owned(), vec![0; WORD_BYTES], false)
}

/// Fills the root table with each writable record's start and end: a count word, then a range per record
/// (`collector::heap_start`). Every writable record is a root, as a static record and the module's cells hold
/// words the collector must trace.
fn finish_roots(mut data: Vec<NativeData>) -> Vec<NativeData> {
    let ranges: Vec<(u32, usize)> = data
        .iter()
        .enumerate()
        .filter(|(_, record)| record.writable)
        .map(|(index, record)| (index as u32, record.bytes.len()))
        .collect();
    let mut bytes = (ranges.len() as u64).to_le_bytes().to_vec();
    let mut addresses = Vec::with_capacity(RANGE_WORDS * ranges.len());
    for (record, length) in ranges {
        let offset = bytes.len() as u32;
        bytes.resize(bytes.len() + RANGE_WORDS * WORD_BYTES, 0);
        addresses.push(NativeDataAddress { offset, data: record, addend: 0 });
        addresses.push(NativeDataAddress {
            offset: offset + WORD_BYTES as u32,
            data: record,
            addend: length as i64,
        });
    }
    let table = &mut data[ROOTS as usize];
    table.bytes = bytes;
    table.data_addresses = addresses;
    data
}

/// A string's bytes as a string value: its length word, then its bytes (`replay_support::text`'s layout).
fn string_value(name: String, text: &str) -> NativeData {
    let word = ValueLayout::string_length_word(text.len() as u64, !text.is_ascii());
    let mut bytes = word.to_le_bytes().to_vec();
    bytes.extend_from_slice(text.as_bytes());
    word_data(name, bytes, false)
}

fn word_data(name: String, bytes: Vec<u8>, writable: bool) -> NativeData {
    NativeData {
        name,
        bytes,
        alignment: quench_runtime::staged::sealed::FIELD_BYTES as u64,
        writable,
        function_addresses: Vec::new(),
        data_addresses: Vec::new(),
    }
}

impl Module<'_> {
    /// The solve's stage.
    pub(super) fn stage(&self) -> std::cell::Ref<'_, Abstract> {
        self.facts.borrow()
    }
}

/// What the program's functions know of each other while one is defined.
pub(super) struct Module<'a> {
    pub(super) program: &'a ResidualProgram,
    pub(super) solved: &'a [Option<Solved>],
    /// The solve's stage: its sites and store, which the closed rows read their facts from.
    pub(super) facts: &'a std::cell::RefCell<Abstract>,
    /// Each reached body’s declaration and signature, indexed by its residual call target.
    pub(super) declared: Vec<Option<(u32, Signature)>>,
    pub(super) entry: u32,
    pub(super) call_conv: ir::CallConv,
    pub(super) context: DecodeContext<'a>,
    pub(super) frontend: ir::TargetFrontendConfig,
    /// The storage proved by the rows and the data index of the environment, if any.
    pub(super) storage: Storage,
    pub(super) cells: Option<u32>,
    /// The lifetime each site's records have, proven from the solve, indexed by site (`lifetime::plans`).
    pub(super) plans: Vec<AllocationPlan>,
    /// The image's data: the entry's path, the root table (`ROOTS`), then each string constant a function reads, by first read.
    data: std::cell::RefCell<(Vec<NativeData>, Vec<Option<u32>>)>,
    /// The data index of each `Lifetime::Static` site's record, declared at its first make.
    statics: std::cell::RefCell<HashMap<Site, u32>>,
}

impl Module<'_> {
    /// The data index of the static record of `site`, `bytes` long, declared at its first make: zeroed and writable,
    /// so the collector scans its words as the image's writable records.
    pub(super) fn static_record(&self, site: Site, bytes: usize) -> u32 {
        if let Some(&known) = self.statics.borrow().get(&site) {
            return known;
        }
        let mut data = self.data.borrow_mut();
        let at = data.0.len() as u32;
        data.0.push(word_data(format!("quench_site_{site}"), vec![0; bytes], true));
        self.statics.borrow_mut().insert(site, at);
        at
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
    pub(super) fn edge_abi(&self, edge: Edge) -> ir::Signature {
        let (_, params, returns) = edge.row();
        let mut abi = ir::Signature::new(self.call_conv);
        abi.params = params.iter().map(|&ty| AbiParam::new(ty)).collect();
        abi.returns = returns.iter().map(|&ty| AbiParam::new(ty)).collect();
        abi
    }

    /// The data index of string constant `index` as a string value, declared at its first read; `None` where the
    /// constant is no string.
    pub(super) fn string_data(&self, index: usize) -> Option<u32> {
        let Some(Constant::String(text)) = self.program.constants.get(index) else {
            return None;
        };
        let mut data = self.data.borrow_mut();
        if let Some(Some(known)) = data.1.get(index) {
            return Some(*known);
        }
        let at = data.0.len() as u32;
        data.0
            .push(string_value(format!("quench_string_{index}"), text));
        if data.1.len() <= index {
            data.1.resize(index + 1, None);
        }
        data.1[index] = Some(at);
        Some(at)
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
fn solve(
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
    mut stage: Abstract,
) -> Result<Vec<u8>, ProgramRefusal> {
    let isa = quench_emit::jit_backend::relocatable_isa(target).map_err(Rule::Isa)?;
    let constants = |index| staged::Constant::from_pool(program, index);
    let context = DecodeContext {
        constant_at: Some(&constants),
        ..DecodeContext::of(program)
    };
    let (entry, solved) = solve(&mut stage, program, context);
    let storage = Storage::of(&stage, &solved).map_err(Rule::Storage)?;
    let plans = lifetime::plans(&stage, &solved);
    let facts = std::cell::RefCell::new(stage);
    let mut module = Module {
        program,
        solved: &solved,
        storage,
        cells: None,
        facts: &facts,
        declared: vec![None; solved.len()],
        entry,
        call_conv: isa.default_call_conv(),
        context,
        frontend: isa.frontend_config(),
        plans,
        data: std::cell::RefCell::new((
            vec![string_value(ENTRY_PATH.to_owned(), entry_path), roots_record()],
            Vec::new(),
        )),
        statics: std::cell::RefCell::new(HashMap::new()),
    };
    let reached = declare(&mut module)?;
    let functions = define(&module, &reached)?;
    let data = finish_roots(module.data.into_inner().0);
    emit_native_module_with_sites("quench_image", functions, data, isa, None)
        .map_err(|error| ProgramRefusal::from(Rule::Emit(error)))
}

/// Fix storage layouts and the ABI of every reached function before emitting any body. A function whose signature
/// refuses is recorded and the others are still declared.
fn declare(module: &mut Module<'_>) -> Result<Vec<u32>, ProgramRefusal> {
    if let Some(bytes) = module.storage.cell_bytes() {
        let mut data = module.data.borrow_mut();
        module.cells = Some(data.0.len() as u32);
        data.0.push(word_data("quench_module_slots".to_owned(), bytes, true));
    }
    let reached: Vec<u32> = (0..module.solved.len() as u32)
        .filter(|&index| module.solved[index as usize].is_some())
        .collect();
    let mut refusals = Vec::new();
    for (order, &index) in reached.iter().enumerate() {
        match function::signature(module, index) {
            Ok(signature) => module.declared[index as usize] = Some(((Edge::ALL.len() + order) as u32, signature)),
            Err(refused) => refusals.push(refuse(module, index, refused)),
        }
    }
    match refusals.is_empty() {
        true => Ok(reached),
        false => Err(ProgramRefusal::Functions(refusals)),
    }
}

/// Define each reached function by its rows; a function whose rows refuse is recorded and the others still defined.
fn define(module: &Module<'_>, reached: &[u32]) -> Result<Vec<NativeFunction>, ProgramRefusal> {
    let mut functions: Vec<NativeFunction> = Edge::ALL
        .iter()
        .map(|&edge| NativeFunction::Import {
            name: edge.row().0.to_owned(),
            signature: module.edge_abi(edge),
        })
        .collect();
    let mut builder_context = FunctionBuilderContext::new();
    let mut refusals = Vec::new();
    for &index in reached {
        match function::define(module, &mut builder_context, index) {
            Ok(defined) => functions.push(NativeFunction::Definition {
                name: symbol(module, index),
                function: defined,
            }),
            Err(refused) => {
                builder_context = FunctionBuilderContext::new();
                refusals.push(refuse(module, index, refused));
            }
        }
    }
    match refusals.is_empty() {
        true => Ok(functions),
        false => Err(ProgramRefusal::Functions(refusals)),
    }
}

/// A reached function's symbol: `main` for the entry, else its index.
fn symbol(module: &Module<'_>, index: u32) -> String {
    match index == module.entry {
        true => "main".to_owned(),
        false => format!("quench_function_{index}"),
    }
}

/// The refusal of reached function `index`, named by its source name or else its inferred one.
fn refuse(module: &Module<'_>, index: u32, refused: Refused) -> FunctionRefusal {
    FunctionRefusal {
        function: index,
        name: function_name(module, index),
        pc: refused.pc,
        reason: refused.reason,
    }
}

fn function_name(module: &Module<'_>, index: u32) -> Option<String> {
    let program = module.program;
    let source = module.solved[index as usize].as_ref().expect("reached body").source;
    let function = program.function(source as usize);
    function
        .name
        .or(function.inferred_name)
        .and_then(|atom| program.atoms.get(atom as usize))
        .map(ToString::to_string)
}
