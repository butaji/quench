//! The program's object: the one solve of the closed program, each function it reaches declared with the
//! signature its facts name, then each defined by its rows (`function`), the support object's edges imported.
use super::function::{self, Signature};
use quench_layers::engine::closed_code::frontend::FunctionBuilderContext;
use quench_layers::engine::closed_code::ir::{self, AbiParam, types};
use quench_layers::engine::{NativeFunction, emit_native_module_with_sites};
use quench_runtime::ResidualProgram;
use quench_runtime::bytecode::Constant;
use quench_runtime::staged::abstract_flow::Solved;
use quench_runtime::staged::abstract_frame::{AbstractFrame, Slot};
use quench_runtime::staged::abstract_program;
use quench_runtime::staged::abstract_stage::Abstract;
use quench_runtime::staged::{self, DecodeContext};
use quench_runtime::vm::jit_backend::NativeTarget;

/// An edge of the support object (`replay_support/edges.rs`) the projection calls: its symbol, parameter and
/// result types. A value crosses to the host only through one of these.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Edge {
    LineInteger,
    LineNumber,
    LineSpace,
    LineEnd,
}

impl Edge {
    pub(super) const ALL: [Edge; 4] = [
        Edge::LineInteger,
        Edge::LineNumber,
        Edge::LineSpace,
        Edge::LineEnd,
    ];

    fn row(self) -> (&'static str, &'static [ir::Type]) {
        match self {
            Edge::LineInteger => ("quench_line_integer", &[types::I64]),
            Edge::LineNumber => ("quench_line_number", &[types::F64]),
            Edge::LineSpace => ("quench_line_space", &[]),
            Edge::LineEnd => ("quench_line_end", &[]),
        }
    }

    /// The declaration index of this edge: the imports come first, in `ALL`'s order.
    pub(super) fn index(self) -> u32 {
        Edge::ALL.iter().position(|edge| *edge == self).unwrap_or(0) as u32
    }
}

/// What the program's functions know of each other while one is defined.
pub(super) struct Module<'a> {
    pub(super) program: &'a ResidualProgram,
    pub(super) solved: &'a [Option<Solved>],
    pub(super) stage: &'a Abstract,
    /// Each reached function's declaration index and signature, by function index.
    pub(super) declared: Vec<Option<(u32, Signature)>>,
    pub(super) entry: u32,
    pub(super) call_conv: ir::CallConv,
    pub(super) context: DecodeContext<'a>,
    pub(super) frontend: ir::TargetFrontendConfig,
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
        let mut abi = ir::Signature::new(self.call_conv);
        abi.params = edge.row().1.iter().map(|&ty| AbiParam::new(ty)).collect();
        abi
    }
}

/// The function a CommonJS wrapper's program makes and returns as its module body
/// (`commonjs::WRAPPER_PREFIX`); a program no wrapper made is its own body.
fn module_body(program: &ResidualProgram) -> u32 {
    use quench_runtime::staged::meaning_facts::made_closure_function;
    use quench_runtime::staged::meaning_residual::{is_load_const_opcode, is_return_opcode};
    let code: Vec<_> = program.function(0).instructions().collect();
    match code.as_slice() {
        [make, rest @ ..]
            if program.kind != quench_runtime::bytecode::ProgramKind::Module
                && rest
                    .iter()
                    .all(|i| is_load_const_opcode(*i) || is_return_opcode(*i)) =>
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
        _ => return None,
    };
    Some(staged::Constant::untyped(value))
}

/// The object of `program` for `target`, or why the projection refuses it.
pub(super) fn object(program: &ResidualProgram, target: &NativeTarget) -> Result<Vec<u8>, String> {
    let isa = quench_runtime::vm::jit_backend::relocatable_isa(target)?;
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
    let solved = abstract_program::solve(&mut stage, program, context, (entry, frame));
    let mut module = Module {
        program,
        solved: &solved,
        stage: &stage,
        declared: vec![None; solved.len()],
        entry,
        call_conv: isa.default_call_conv(),
        context,
        frontend: isa.frontend_config(),
    };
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
    emit_native_module_with_sites("quench_image", functions, Vec::new(), isa, None)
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
