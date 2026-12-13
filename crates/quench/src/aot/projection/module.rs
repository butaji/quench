//! The program's object: the one solve of the closed program, each function it reaches declared with the
//! signature its facts name, then each defined by its rows (`function`), the support object's edges imported.
use super::function::{self, Signature};
use quench_layers::engine::closed_code::frontend::FunctionBuilderContext;
use quench_layers::engine::closed_code::ir::{self, AbiParam, types};
use quench_layers::engine::{NativeData, NativeFunction, emit_native_module_with_sites};
use quench_runtime::ResidualProgram;
use quench_runtime::bytecode::Constant;
use quench_runtime::staged::abstract_flow::Solved;
use quench_runtime::staged::abstract_frame::{AbstractFrame, Slot};
use quench_runtime::staged::abstract_program;
use quench_runtime::staged::abstract_stage::Abstract;
use quench_runtime::staged::value_encoding::ValueLayout;
use quench_runtime::staged::{self, DecodeContext};
use quench_runtime::vm::native_code::NativeTarget;

/// An edge of the support object (`replay_support/edges.rs`) the projection calls: its symbol, parameter and
/// result types. A value crosses to the host only through one of these. A string is a string value's word: the
/// address of its length word and bytes, or `undefined`'s or `null`'s word.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Edge {
    LineInteger,
    LineNumber,
    LineString,
    LineSpace,
    LineEnd,
    ArgumentCount,
    ArgumentString,
    StringNumber,
    TextBegin,
    TextString,
    TextNumber,
    TextValue,
    Allocate,
    TimeValue,
}

const WORD: ir::Type = types::I64;

impl Edge {
    pub(super) const ALL: [Edge; 14] = [
        Edge::LineInteger,
        Edge::LineNumber,
        Edge::LineString,
        Edge::LineSpace,
        Edge::LineEnd,
        Edge::ArgumentCount,
        Edge::ArgumentString,
        Edge::StringNumber,
        Edge::TextBegin,
        Edge::TextString,
        Edge::TextNumber,
        Edge::TextValue,
        Edge::Allocate,
        Edge::TimeValue,
    ];

    /// The edge's symbol, parameter types and result types.
    fn row(self) -> (&'static str, &'static [ir::Type], &'static [ir::Type]) {
        match self {
            Edge::LineInteger => ("quench_line_integer", &[types::I64], &[]),
            Edge::LineNumber => ("quench_line_number", &[types::F64], &[]),
            Edge::LineString => ("quench_line_string", &[WORD], &[]),
            Edge::LineSpace => ("quench_line_space", &[], &[]),
            Edge::LineEnd => ("quench_line_end", &[], &[]),
            Edge::ArgumentCount => ("quench_argument_count", &[], &[types::I32]),
            Edge::ArgumentString => ("quench_argument_string", &[types::F64], &[WORD]),
            Edge::StringNumber => ("quench_string_value_number", &[WORD], &[types::F64]),
            Edge::TextBegin => ("quench_text_begin", &[], &[]),
            Edge::TextString => ("quench_text_string_value", &[WORD], &[]),
            Edge::TextNumber => ("quench_text_number", &[types::F64], &[]),
            Edge::TextValue => ("quench_text_string", &[], &[WORD]),
            Edge::Allocate => ("quench_arena_allocate", &[WORD], &[WORD]),
            Edge::TimeValue => ("quench_time_value", &[], &[types::F64]),
        }
    }

    /// The declaration index of this edge: the imports come first, in `ALL`'s order.
    pub(super) fn index(self) -> u32 {
        Edge::ALL.iter().position(|edge| *edge == self).unwrap_or(0) as u32
    }
}

/// The data symbol of the entry's path, a string value: `process.argv[1]`.
pub(super) const ENTRY_PATH: &str = "quench_entry_path";

/// A string's bytes as a string value: its length word, then its bytes (`replay_support::text`'s layout).
fn string_value(name: String, text: &str) -> NativeData {
    let flag = if text.is_ascii() { 0 } else { ValueLayout::STRING_NON_ASCII };
    let mut bytes = (text.len() as u64 | flag).to_le_bytes().to_vec();
    bytes.extend_from_slice(text.as_bytes());
    NativeData {
        name,
        bytes,
        alignment: 8,
        writable: false,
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
    /// Each reached function's declaration index and signature, by function index.
    pub(super) declared: Vec<Option<(u32, Signature)>>,
    pub(super) entry: u32,
    pub(super) call_conv: ir::CallConv,
    pub(super) context: DecodeContext<'a>,
    pub(super) frontend: ir::TargetFrontendConfig,
    /// The one function each reached method call (`Callee::Method`) calls, by (function, pc): what the receiver's
    /// method atom reads where the solve proves it one closure.
    pub(super) methods: std::collections::HashMap<(u32, usize), u32>,
    /// The module body's environment as static cells (`statics`), and the data index of the cells, if any.
    pub(super) statics: super::statics::Statics,
    pub(super) cells: Option<u32>,
    /// Why each instruction that reads a Date as other than its time value refuses (`dates`).
    pub(super) misread_dates: std::collections::HashMap<(u32, usize), String>,
    /// The records of each allocation site (`objects`).
    pub(super) layouts: super::objects::Layouts,
    /// The image's data: the entry's path, then each string constant a function reads, by first read.
    data: std::cell::RefCell<(Vec<NativeData>, Vec<Option<u32>>)>,
}

impl Module<'_> {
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

/// The function a CommonJS wrapper's program makes and returns as its module body
/// (`commonjs::WRAPPER_PREFIX`); a program no wrapper made is its own body.
fn module_body(program: &ResidualProgram) -> u32 {
    use quench_runtime::staged::meaning_facts::made_closure_function;
    use quench_runtime::staged::row_facts::RowFacts;
    let code: Vec<_> = program.function(0).instructions().collect();
    match code.as_slice() {
        [make, rest @ ..]
            if program.kind != quench_runtime::bytecode::ProgramKind::Module
                && rest
                    .iter()
                    .all(|i| {
                        let facts = RowFacts::of(*i);
                        facts.load_constant || facts.return_record
                    }) =>
        {
            made_closure_function(*make).unwrap_or(0)
        }
        _ => 0,
    }
}

/// The program's constants as the solve and the rows type them: Numbers, Booleans, `null`, `undefined`.
pub(super) fn constant_at(program: &ResidualProgram, index: usize) -> Option<staged::Constant> {
    let value = match program.constants.get(index)? {
        Constant::Number(number) => quench_runtime::Value::number(*number),
        Constant::ExactInt64(integer) => {
            quench_runtime::Value::integer(i32::try_from(*integer).ok()?)
        }
        Constant::Float64(float) => quench_runtime::Value::from_float_bits64(float.to_bits()),
        Constant::Boolean(boolean) => quench_runtime::Value::boolean(*boolean),
        Constant::Null => quench_runtime::Value::NULL,
        Constant::Undefined => quench_runtime::Value::UNDEFINED,
        // A string's word is the data the image places (`string_data`): the solve keeps its type alone.
        Constant::String(_) | Constant::StringUnits(_) => {
            let text = quench_runtime::typed_ir::Type::language(quench_runtime::ValueType::String);
            return Some(staged::Constant { value: quench_runtime::Value::UNDEFINED, ty: text });
        }
        _ => return None,
    };
    Some(staged::Constant::untyped(value))
}

/// The object of `program` for `target`, or why the projection refuses it.
pub(super) fn object(
    program: &ResidualProgram,
    target: &NativeTarget,
    entry_path: &str,
) -> Result<Vec<u8>, String> {
    let isa = quench_compiled::jit_backend::relocatable_isa(target)?;
    let entry = module_body(program);
    let constants = |index: usize| constant_at(program, index);
    let context = DecodeContext {
        constant_at: Some(&constants),
        ..DecodeContext::of(program)
    };
    let mut frame = AbstractFrame::new(
        usize::from(program.function(entry as usize).registers),
        Slot::ANY,
    );
    frame.slots.fill(Slot::ANY);
    let mut stage = Abstract::default();
    stage.close_host(host_names());
    let solved = abstract_program::solve(&mut stage, program, context, (entry, frame));
    let methods = method_callees(&mut stage, program, &solved, context);
    let viewed = super::dates::view(&stage, program, context, &solved);
    let facts = std::cell::RefCell::new(stage);
    let mut module = Module {
        program,
        solved: &viewed.solved,
        misread_dates: viewed.refused,
        statics: super::statics::Statics::default(),
        cells: None,
        facts: &facts,
        declared: vec![None; solved.len()],
        entry,
        call_conv: isa.default_call_conv(),
        context,
        frontend: isa.frontend_config(),
        methods,
        layouts: super::objects::Layouts::default(),
        data: std::cell::RefCell::new((
            vec![string_value(ENTRY_PATH.to_owned(), entry_path)],
            Vec::new(),
        )),
    };
    module.layouts = super::objects::Layouts::of(&module)?;
    module.statics = super::statics::Statics::of(&module)?;
    if let Some(cells) = module.statics.data() {
        let mut data = module.data.borrow_mut();
        module.cells = Some(data.0.len() as u32);
        data.0.push(cells);
    }
    let reached: Vec<u32> = (0..solved.len() as u32)
        .filter(|&index| solved[index as usize].is_some())
        .collect();
    for (order, &index) in reached.iter().enumerate() {
        let signature = function::signature(&module, index)
            .map_err(|why| format!("{}: {why}", function_name(program, index)))?;
        module.declared[index as usize] = Some(((Edge::ALL.len() + order) as u32, signature));
    }
    let mut functions: Vec<NativeFunction> = Edge::ALL
        .iter()
        .map(|&edge| NativeFunction::Import {
            name: edge.row().0.to_owned(),
            signature: module.edge_abi(edge),
        })
        .collect();
    let mut builder_context = FunctionBuilderContext::new();
    let mut refusals = Vec::new();
    for &index in &reached {
        match function::define(&module, &mut builder_context, index) {
            Ok(defined) => functions.push(NativeFunction::Definition {
                name: symbol(&module, index),
                function: defined,
            }),
            Err(reason) => {
                builder_context = FunctionBuilderContext::new();
                refusals.push(format!("{}: {reason}", function_name(program, index)));
            }
        }
    }
    if !refusals.is_empty() {
        return Err(refusals.join("; "));
    }
    let data = module.data.into_inner().0;
    emit_native_module_with_sites("quench_image", functions, data, isa, None)
}

/// The global names the Node host binds, the realm's included, read from a host of the build's own: a name the
/// program reads past these and its own raises.
fn host_names() -> Vec<String> {
    let host = crate::host::NodeHost::with_capabilities(Vec::new(), crate::host::HostCapabilities::all());
    quench_runtime::Runtime::new(host).global_names()
}

/// The one closure each reached method call calls (`Module::methods`), read from its receiver's facts once the solve
/// settled.
fn method_callees(
    stage: &mut Abstract,
    program: &ResidualProgram,
    solved: &[Option<Solved>],
    context: DecodeContext<'_>,
) -> std::collections::HashMap<(u32, usize), u32> {
    use quench_runtime::staged::{Callee, Invocation, Receiver};
    let mut methods = std::collections::HashMap::new();
    for (index, solve) in solved.iter().enumerate() {
        let Some(solve) = solve else { continue };
        for (pc, instruction) in program.function(index).instructions().enumerate() {
            let Some(Some(before)) = solve.before.get(pc) else { continue };
            let Some(site) = Invocation::of(instruction.split_return().0, context) else { continue };
            let Callee::Method { atom, .. } = site.callee else { continue };
            let receiver = match site.receiver {
                Receiver::Register(register) => before.slots[usize::from(register)],
                Receiver::This { path: None } => before.this,
                _ => continue,
            };
            let method = stage.named_load(receiver, atom);
            if let Some(function) = super::homes::closure(stage, method) {
                methods.insert((index as u32, pc), function);
            }
        }
    }
    methods
}

/// A reached function's symbol: `main` for the entry, else its index.
fn symbol(module: &Module<'_>, index: u32) -> String {
    match index == module.entry {
        true => "main".to_owned(),
        false => format!("quench_function_{index}"),
    }
}

/// A function's name as a refusal names it.
fn function_name(program: &ResidualProgram, index: u32) -> String {
    let function = program.function(index as usize);
    function
        .name
        .or(function.inferred_name)
        .and_then(|atom| program.atoms.get(atom as usize))
        .map_or_else(
            || format!("function {index}"),
            |name| format!("function {index} ({name})"),
        )
}
