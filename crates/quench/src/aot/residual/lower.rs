//! A residual program's object (`aot::residual`): each function its entry reaches, lowered
//! from its bytecode over the kinds the analysis solved (`kinds`), as one Cranelift function
//! whose registers are variables of their kind, and calls of the support object's edge rows
//! (`replay_support/edges.rs`) where a value crosses the edge. Function 0 is the image's `main`.
use super::emit::Provenance;
use super::kinds::{Analysis, FunctionKinds, Val};
use quench_layers::engine::closed_code::frontend::{FunctionBuilder, FunctionBuilderContext};
use quench_layers::engine::closed_code::ir::{self, AbiParam, TargetIsa, types};
use quench_layers::engine::{
    NATIVE_FUNCTION_NAMESPACE, NativeData, NativeFunction, emit_native_module_with_sites,
};
use quench_runtime::ResidualProgram;
use quench_runtime::vm::jit_backend::NativeTarget;

#[path = "lower/edges.rs"]
mod edges;
#[path = "lower/variables.rs"]
mod variables;
pub(super) use edges::{EDGES, Edge, T};
pub(super) use variables::{Key, POINTER_ELEMENT, Variables};

/// The import index of the bump record (`host::BUMP_SYMBOL`), the one support symbol past the edge rows the residual
/// takes the address of rather than calls; the reached functions are declared after it.
pub(super) const BUMP_IMPORT: u32 = EDGES.len() as u32;
/// The entry's symbol in a program its engine's process runs first, where a failed check restarts the run as the
/// engine's (`kinds::Host::Engine`): beside the engine's own `main` (`memory::run`, `run_linked`).
pub(crate) const ENGINE_ENTRY: &str = "quench_residual_main";

/// The entry's symbol: the process's `main` in an image of its own, else `ENGINE_ENTRY`.
fn entry_symbol(module: &Module<'_>) -> &'static str {
    match module.analysis.facts.run.fallback() {
        true => ENGINE_ENTRY,
        false => "main",
    }
}

const DEFINED_FROM: usize = BUMP_IMPORT as usize + 1;

/// The ABI type of numeric rank `rank` (`Val::rank`).
pub(super) fn rank_type(rank: u8) -> ir::Type {
    [types::I32, types::I64, types::F64][usize::from(rank)]
}

/// What the module knows of every function while it lowers one: its declaration index and
/// What the module knows of every function while it lowers one: its declaration index and
/// signature, by bytecode function index.
pub(super) struct Module<'a> {
    pub(super) program: &'a ResidualProgram,
    pub(super) analysis: &'a Analysis,
    /// Each function's declaration index and signature, by bytecode function index; `None` for
    /// a function the program does not reach.
    pub(super) declared: Vec<Option<(u32, ir::Signature)>>,
    pub(super) call_conv: ir::CallConv,
    /// Whether the target has the preserving rows' trampolines (`preserving::RECORDED_ISA`).
    pub(super) preserving: bool,
    pub(super) pointer: ir::Type,
    pub(super) entry_path: Vec<u8>,
    pub(super) frontend: ir::TargetFrontendConfig,
    /// Per function, the parameters and `this` it confines to its caller's frame (`param_escape`).
    pub(super) confined: Vec<quench_runtime::bitset::BitSet>,
}

impl Module<'_> {
    pub(super) fn signature(&self, params: &[T], returns: &[T]) -> ir::Signature {
        let abi = |types: &[T]| {
            types
                .iter()
                .map(|t| {
                    AbiParam::new(match t {
                        T::I8 => types::I8,
                        T::I32 => types::I32,
                        T::I64 => types::I64,
                        T::F64 => types::F64,
                        T::P => self.pointer,
                    })
                })
                .collect::<Vec<_>>()
        };
        let mut signature = ir::Signature::new(self.call_conv);
        // An int32 parameter arrives zero-extended to the word: each caller extends it once, and the callee's
        // 64-bit uses of it (an index, a loop counter it seeds) need no extension of their own.
        signature.params = abi(params)
            .into_iter()
            .map(|param| match param.value_type == types::I32 {
                true => param.uext(),
                false => param,
            })
            .collect();
        signature.returns = abi(returns);
        signature
    }

    /// The symbol and signature the image imports the edge row at `index` of `EDGES` by: a preserving row's trampoline
    /// with every register kept (`preserving`).
    pub(super) fn edge_import(&self, index: usize) -> (String, ir::Signature) {
        let (name, params, returns) = EDGES[index];
        let signature = self.signature(params, returns);
        super::preserving::import(self, index, name, signature)
    }

    /// The declaration index and signature of the reached function `index`.
    pub(super) fn declaration(&self, index: u32) -> Result<&(u32, ir::Signature), String> {
        self.declared
            .get(index as usize)
            .and_then(Option::as_ref)
            .ok_or_else(|| "a function without its declaration".into())
    }

    /// A reached function's signature: its object `this` first, then one parameter per numeric
    /// or object parameter kind, and its numeric or object return; the entry is `main`,
    /// returning its exit status.
    fn function_signature(
        &self,
        index: u32,
        kinds: &FunctionKinds,
    ) -> Result<ir::Signature, String> {
        if index == self.analysis.entry {
            return Ok(self.signature(&[], &[T::I32]));
        }
        // A bound closure's maker's record first (`Facts::bound`), then an object `this`, then its parameters.
        let environment = self.analysis.facts.bound(index).then_some(T::P);
        let this = kinds.this.is_pointer().then_some(T::P);
        let params = kinds
            .params
            .iter()
            .map(|value| value_abi(index, value))
            .collect::<Result<Vec<_>, _>>()?;
        let returns = value_abi(index, &kinds.returns)?;
        let params: Vec<T> = environment
            .into_iter()
            .chain(this)
            .chain(params.into_iter().flatten())
            .collect();
        // Every function but the entry takes the tail convention: a call it returns as it is becomes a tail call, and
        // a call a handler protects needs it for its exceptions.
        let mut signature = self.signature(&params, &returns);
        signature.call_conv = ir::CallConv::Tail;
        Ok(signature)
    }
}

/// The ABI types of a value of a reached function `index`: a string's bytes pass as their address and length
/// (`Held::Bytes`), a value the build holds no word of passes none.
fn value_abi(index: u32, value: &Val) -> Result<Vec<T>, String> {
    match value {
        value if value.held_pair() => Ok(vec![T::P, T::P]),
        Val::Concat(_) | Val::Top | Val::Method(_) => {
            Err(format!("function {index} passes {value:?}"))
        }
        value if value.is_pointer() => Ok(vec![T::P]),
        Val::Boolean => Ok(vec![T::I8]),
        value => Ok(value
            .held_rank()
            .map(|rank| [T::I32, T::I64, T::F64][usize::from(rank)])
            .into_iter()
            .collect()),
    }
}

/// The support object's imports: the edge rows in `EDGES` order, then the bump record's symbol.
fn imports(module: &Module<'_>) -> Vec<NativeFunction> {
    let mut functions: Vec<NativeFunction> = (0..EDGES.len())
        .map(|index| {
            let (name, signature) = module.edge_import(index);
            NativeFunction::Import { name, signature }
        })
        .collect();
    functions.push(NativeFunction::Import {
        name: super::host::BUMP_SYMBOL.to_owned(),
        signature: module.signature(&[], &[]),
    });
    functions
}

/// The object of `program`, whose kinds are `analysis`; `entry_path` is `process.argv[1]`.
pub(super) fn object(
    program: &ResidualProgram,
    analysis: &Analysis,
    entry_path: &str,
    target: &NativeTarget,
) -> Result<(Vec<u8>, Provenance), String> {
    let isa = quench_runtime::vm::jit_backend::relocatable_isa(target)?;
    // A call that may throw names its callee from the source (`throw_not_function`): the source's call sites are
    // parsed once here, not each function's text once per such call.
    program.freeze_native_diagnostics();
    // Leaves are spliced as each definition is emitted, callees first (`callees_first`), as the in-process build does.
    let mut splicer = quench_layers::engine::LeafSplicer::new(&*isa);
    let definition = |index, name, function| {
        let function = splicer.splice(index, function)?;
        Ok(NativeFunction::Definition { name, function })
    };
    let (mut functions, defined, records, sites, provenance) =
        functions(program, analysis, entry_path, &*isa, definition)?;
    functions.extend(defined);
    Ok((
        emit_native_module_with_sites("quench_residual_image", functions, records, isa, sites)?,
        provenance,
    ))
}

/// A program's functions: the support object's edge rows as imports (`EDGES`), then what `define` made of each
/// reached function, by declaration index after them; the data they address, the site table's record, and where
/// their instructions came from.
pub(super) type Functions<T> = (
    Vec<NativeFunction>,
    Vec<T>,
    Vec<NativeData>,
    Option<usize>,
    Provenance,
);

/// The functions of `program` for `isa`, each reached function, the entry as `main`, handed to `define` with its
/// declaration index as it is emitted, callees first (`define_functions`).
pub(super) fn functions<T>(
    program: &ResidualProgram,
    analysis: &Analysis,
    entry_path: &str,
    isa: &dyn TargetIsa,
    define: impl FnMut(usize, String, ir::Function) -> Result<T, String>,
) -> Result<Functions<T>, String> {
    let mut module = Module {
        program,
        analysis,
        declared: vec![None; analysis.functions.len()],
        call_conv: isa.default_call_conv(),
        preserving: isa.name() == super::preserving::RECORDED_ISA,
        pointer: isa.pointer_type(),
        entry_path: entry_path.as_bytes().to_vec(),
        frontend: isa.frontend_config(),
        confined: super::param_escape::confined(program, analysis),
    };
    let reached: Vec<(u32, &FunctionKinds)> = analysis
        .functions
        .iter()
        .enumerate()
        .filter_map(|(index, kinds)| Some((index as u32, kinds.as_ref()?)))
        .collect();
    for (order, (index, kinds)) in reached.iter().enumerate() {
        let signature = module.function_signature(*index, kinds)?;
        module.declared[*index as usize] = Some(((DEFINED_FROM + order) as u32, signature));
    }
    let functions = imports(&module);
    let mut data = crate::aot::replay_data::Data::default();
    let (defined, provenance) = define_functions(&module, &mut data, &reached, define)?;
    data.finish_roots();
    let sites = data.sites.map(|index| index as usize);
    Ok((functions, defined, data.records, sites, provenance))
}

/// What `define` made of each definition of `reached`, in its order, emitted callees first (`callees_first`), and
/// where their instructions came from. Past the first refusal nothing more is defined: the program declines.
fn define_functions<T>(
    module: &Module<'_>,
    data: &mut crate::aot::replay_data::Data,
    reached: &[(u32, &FunctionKinds)],
    mut define: impl FnMut(usize, String, ir::Function) -> Result<T, String>,
) -> Result<(Vec<T>, Provenance), String> {
    let mut context = FunctionBuilderContext::new();
    let mut provenance = Provenance::default();
    let mut defined: Vec<Option<T>> = (0..reached.len()).map(|_| None).collect();
    // Every function's refusal, not the first one's: one compile names each blocker (R-cb).
    let mut refusals = Vec::new();
    for at in super::callees_first::order(module.program, module.analysis, reached) {
        let (index, kinds) = reached[at];
        let (function, emitted) = match emit_function(module, data, &mut context, index, kinds) {
            Ok(emitted) => emitted,
            Err(refusal) => {
                refusals.push(refusal);
                continue;
            }
        };
        provenance += emitted;
        let name = match index == module.analysis.entry {
            true => entry_symbol(module).to_owned(),
            false => super::symbol_name(module, index),
        };
        if refusals.is_empty() {
            defined[at] = Some(define(DEFINED_FROM + at, name, function)?);
        }
    }
    if !refusals.is_empty() {
        return Err(refusals.join("; "));
    }
    Ok((defined.into_iter().flatten().collect(), provenance))
}

/// The function `index` as a Cranelift function, with its provenance. A call the field table cannot summarize (the
/// emitter reports it) makes the function re-emitted without the table: every call then kills every cached field.
/// Clears what an aborted emission leaves behind: the builder context's state and the data's symbols.
fn forget(context: &mut FunctionBuilderContext, data: &mut crate::aot::replay_data::Data) {
    *context = FunctionBuilderContext::new();
    data.forget_symbols();
}

fn emit_function(
    module: &Module<'_>,
    data: &mut crate::aot::replay_data::Data,
    context: &mut FunctionBuilderContext,
    index: u32,
    kinds: &FunctionKinds,
) -> Result<(ir::Function, Provenance), String> {
    match emit_with(module, data, context, index, kinds, true) {
        // An aborted attempt leaves the shared builder context and the data's symbols of the thrown-away function
        // dirty: the retry, and every function after either attempt, starts from fresh ones.
        Err(_) => {
            forget(context, data);
            let retried = emit_with(module, data, context, index, kinds, false);
            if retried.is_err() {
                forget(context, data);
            }
            retried
        }
        emitted => emitted,
    }
}

fn emit_with(
    module: &Module<'_>,
    data: &mut crate::aot::replay_data::Data,
    context: &mut FunctionBuilderContext,
    index: u32,
    kinds: &FunctionKinds,
    forwarding: bool,
) -> Result<(ir::Function, Provenance), String> {
    let (declared, signature) = module.declaration(index)?.clone();
    let name = ir::UserFuncName::user(NATIVE_FUNCTION_NAMESPACE, declared);
    let mut function = ir::Function::with_name_signature(name, signature);
    let mut builder = FunctionBuilder::new(&mut function, context);
    let mut emitter = super::emit::Emitter::new(module, data, &mut builder, index, kinds)?;
    if !forwarding {
        emitter.fields = super::field_cache::FieldCache::off(emitter.code.len());
    }
    let provenance = emitter.run()?;
    builder.finalize(module.frontend);
    super::preserving::preserving(&mut function);
    Ok((function, provenance))
}
