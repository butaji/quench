//! A residual program's object (`aot::residual`): each function its entry reaches, lowered
//! from its bytecode over the kinds the analysis solved (`kinds`), as one Cranelift function
//! whose registers are variables of their kind, and calls of the support object's edge rows
//! (`replay_support/edges.rs`) where a value crosses the edge. Function 0 is the image's `main`.
use super::emit::Provenance;
use super::kinds::{Analysis, FunctionKinds, Val};
use quench_layers::engine::closed_code::frontend::{
    FunctionBuilder, FunctionBuilderContext, Variable,
};
use quench_layers::engine::closed_code::ir::{self, AbiParam, TargetIsa, types};
use quench_layers::engine::{
    NATIVE_FUNCTION_NAMESPACE, NativeData, NativeFunction, emit_native_module_with_sites,
};
use quench_runtime::ResidualProgram;
use quench_runtime::bitset::BitSet;
use quench_runtime::vm::jit_backend::NativeTarget;
use std::collections::{BTreeMap, BTreeSet};

#[path = "lower/edges.rs"]
mod edges;
use edges::T;
pub(super) use edges::{EDGES, Edge};

/// The ABI type of numeric rank `rank` (`Val::rank`).
pub(super) fn rank_type(rank: u8) -> ir::Type {
    [types::I32, types::I64, types::F64][usize::from(rank)]
}

/// What the module knows of every function while it lowers one: its declaration index and
/// signature, by bytecode function index.
pub(super) struct Module<'a> {
    pub(super) program: &'a ResidualProgram,
    pub(super) analysis: &'a Analysis,
    /// Each function's declaration index and signature, by bytecode function index; `None` for
    /// a function the program does not reach.
    pub(super) declared: Vec<Option<(u32, ir::Signature)>>,
    pub(super) call_conv: ir::CallConv,
    pub(super) pointer: ir::Type,
    pub(super) entry_path: Vec<u8>,
    pub(super) frontend: ir::TargetFrontendConfig,
    /// The functions that never collect (`collects`): none until one is emitted without a safepoint, so each starts as one
    /// that may collect.
    pub(super) quiet: std::cell::RefCell<BitSet>,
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
        signature.params = abi(params);
        signature.returns = abi(returns);
        signature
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

/// The ABI types function `index` passes a value of kind `value` as: a string's bytes as their address and length
/// (`Held::Bytes`), an object as its pointer, a number as its rank's type.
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
    let (functions, records, sites, provenance) = functions(program, analysis, entry_path, &*isa)?;
    Ok((
        emit_native_module_with_sites("quench_residual_image", functions, records, target, sites)?,
        provenance,
    ))
}

/// The functions of `program` for `isa`, the support object's edge rows first as imports
/// (`EDGES`), then each reached function, the entry as `main`; the data they address; and where their
/// instructions came from.
pub(super) fn functions(
    program: &ResidualProgram,
    analysis: &Analysis,
    entry_path: &str,
    isa: &dyn TargetIsa,
) -> Result<
    (
        Vec<NativeFunction>,
        Vec<NativeData>,
        Option<usize>,
        Provenance,
    ),
    String,
> {
    let mut module = Module {
        program,
        analysis,
        declared: vec![None; analysis.functions.len()],
        call_conv: isa.default_call_conv(),
        pointer: isa.pointer_type(),
        entry_path: entry_path.as_bytes().to_vec(),
        frontend: isa.frontend_config(),
        quiet: std::cell::RefCell::new(BitSet::new(analysis.functions.len())),
    };
    let reached = reached(analysis);
    declare(&mut module, &reached)?;
    let mut functions = import_edges(&module);
    let mut data = crate::aot::replay::Data::default();
    let (defined, provenance) = define_functions(&module, &mut data, &reached)?;
    functions.extend(defined);
    data.finish_roots();
    let sites = data.sites.map(|index| index as usize);
    Ok((functions, data.records, sites, provenance))
}

/// The reached functions of `analysis` by index, with their kinds.
fn reached(analysis: &Analysis) -> Vec<(u32, &FunctionKinds)> {
    analysis
        .functions
        .iter()
        .enumerate()
        .filter_map(|(index, kinds)| Some((index as u32, kinds.as_ref()?)))
        .collect()
}

/// Declares each of `reached` as a definition after the edge rows, in its order, with its signature.
fn declare(module: &mut Module<'_>, reached: &[(u32, &FunctionKinds)]) -> Result<(), String> {
    for (order, (index, kinds)) in reached.iter().enumerate() {
        let signature = module.function_signature(*index, kinds)?;
        module.declared[*index as usize] = Some(((EDGES.len() + order) as u32, signature));
    }
    Ok(())
}

/// The support object's edge rows as imports, in `EDGES` order.
fn import_edges(module: &Module<'_>) -> Vec<NativeFunction> {
    EDGES
        .iter()
        .map(|(name, params, returns)| NativeFunction::Import {
            name: (*name).to_owned(),
            signature: module.signature(params, returns),
        })
        .collect()
}

/// The definitions of `reached`, in its order, emitted callees first (`collects::order`), and where their
/// instructions came from.
fn define_functions(
    module: &Module<'_>,
    data: &mut crate::aot::replay::Data,
    reached: &[(u32, &FunctionKinds)],
) -> Result<(Vec<NativeFunction>, Provenance), String> {
    let mut context = FunctionBuilderContext::new();
    let mut provenance = Provenance::default();
    let mut defined: Vec<Option<NativeFunction>> = (0..reached.len()).map(|_| None).collect();
    // Every function's refusal, not the first one's: one compile names each blocker (R-cb).
    let mut refusals = Vec::new();
    for at in super::collects::order(module.program, module.analysis, reached) {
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
            true => "main".to_owned(),
            false => super::symbol_name(module, index),
        };
        defined[at] = Some(NativeFunction::Definition { name, function });
    }
    if !refusals.is_empty() {
        return Err(refusals.join("; "));
    }
    Ok((defined.into_iter().flatten().collect(), provenance))
}

/// A variable's key: a frame slot (a register, then an environment local) and the numeric
/// rank or edge value it holds there.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(super) enum Key {
    Numeric(usize, u8),
    /// An argument's bytes and their length.
    Bytes(usize),
    Length(usize),
    /// A `+`'s captured operand (`kinds::Piece::Value`), by its pc and side: a number of its
    /// rank, or an argument's bytes and length.
    Piece(u32, u8, u8),
    PieceBytes(u32, u8),
    PieceLength(u32, u8),
    /// An object's address in a frame slot.
    Pointer(usize),
    /// A constructor's or method's object.
    This,
    /// The object pointer `this.F` holds as a field a store made available (`field_cache`), by atom.
    Field(u32),
    /// A boolean in a frame slot.
    Boolean(usize),
    /// Element `index` of the array literal at `pc`, built once per entry of this function: the
    /// value its definition stored, held in a variable of the element's kind (rank, or 0xff for a pointer).
    Element(u32, usize, u8),
    /// The parameter at positional argument `usize` on entry, saved for an `arguments` read (`Emitter::save_argument`),
    /// by rank (`POINTER_ELEMENT` for a pointer).
    Argument(usize, u8),
    /// The bytes and the length of a text parameter at positional argument `usize` on entry, saved the same way.
    ArgumentBytes(usize),
    ArgumentLength(usize),
    /// The arena mark of a function that owns its objects.
    Mark,
    /// A bound closure's maker's environment record, its first parameter (`Facts::bound`).
    Environment,
    /// The environment record a function keeps (`Facts::records`), allocated at its entry.
    Record,
    /// A growing array's length word, held for the array in frame slot `usize` (`Variables::header`).
    GrownLength(usize),
    /// A growing array's values pointer, held for the array in frame slot `usize` (`Variables::header`).
    GrownValues(usize),
}

/// The rank byte of a pointer element (`Key::Element`).
pub(super) const POINTER_ELEMENT: u8 = u8::MAX;

/// The variables of one function, declared on first use with their type.
pub(super) struct Variables {
    map: BTreeMap<Key, Variable>,
    pointer: ir::Type,
    /// The growing arrays' sites (`Facts::grown`): an array of one of them holds its header in variables.
    grown: BTreeSet<(u32, u32)>,
    /// The registers the instruction being emitted reads at their stepped values (`loop_step::step_reads`).
    pub(super) steps: Vec<super::loop_step::StepRead>,
    /// Each loop of the function as `(head, latch)` (`loop_access::loops`): only inside one does a header live in variables.
    loops: Vec<(usize, usize)>,
    /// The pc of the instruction being emitted.
    pub(super) at: usize,
}

impl Variables {
    pub(super) fn new(
        pointer: ir::Type,
        grown: BTreeSet<(u32, u32)>,
        loops: Vec<(usize, usize)>,
    ) -> Self {
        Self {
            map: BTreeMap::new(),
            pointer,
            grown,
            steps: Vec::new(),
            loops,
            at: 0,
        }
    }

    /// Whether `pc` lies in a loop: a header read there each iteration stays in its variables, loaded where the loop is
    /// entered (`enters_loop`) and after each call in it; anywhere else a read loads it from the record, so straight code
    /// keeps no header live across it.
    pub(super) fn looped(&self, pc: usize) -> bool {
        self.loops
            .iter()
            .any(|&(head, latch)| (head..=latch).contains(&pc))
    }

    /// `looped` at the instruction being emitted.
    pub(super) fn holds_headers(&self) -> bool {
        self.looped(self.at)
    }

    /// Whether going from `from` (`None` at the entry) to `to` enters loops from straight code: from inside any loop the
    /// header variables already hold, so an inner loop's entry loads nothing.
    pub(super) fn enters_loop(&self, from: Option<usize>, to: usize) -> bool {
        self.looped(to) && !from.is_some_and(|from| self.looped(from))
    }

    /// Whether a register of `kind` holds a growing array (or a union of them, all growing): its header (length and
    /// values pointer) is kept in variables, defined where the register is written and reloaded after a call.
    pub(super) fn header(&self, kind: &Val) -> bool {
        match kind {
            Val::Array(function, pc) => self.grown.contains(&(*function, *pc)),
            Val::Arrays(sites) => sites.get().iter().all(|site| self.grown.contains(site)),
            _ => false,
        }
    }

    pub(super) fn get(&mut self, builder: &mut FunctionBuilder<'_>, key: Key) -> Variable {
        let pointer = self.pointer;
        *self.map.entry(key).or_insert_with(|| {
            let ty = match key {
                Key::Numeric(_, rank) | Key::Piece(_, _, rank) => rank_type(rank),
                Key::Boolean(_) => types::I8,
                Key::Element(_, _, rank) if rank != POINTER_ELEMENT => rank_type(rank),
                Key::Element(..) => pointer,
                Key::Argument(_, rank) if rank != POINTER_ELEMENT => rank_type(rank),
                Key::Argument(..) => pointer,
                Key::ArgumentBytes(_) | Key::ArgumentLength(_) => pointer,
                Key::GrownLength(_) => types::I32,
                Key::GrownValues(_) => pointer,
                Key::Bytes(_)
                | Key::Length(_)
                | Key::PieceBytes(..)
                | Key::PieceLength(..)
                | Key::Pointer(_)
                | Key::This
                | Key::Field(_)
                | Key::Mark
                | Key::Environment
                | Key::Record => pointer,
            };
            builder.declare_var(ty)
        })
    }
}

/// The function `index` as a Cranelift function, with its provenance. A call the field table cannot summarize (the
/// emitter reports it) makes the function re-emitted without the table: every call then kills every cached field.
/// Clears what an aborted emission leaves behind: the builder context's state and the data's symbols.
fn forget(context: &mut FunctionBuilderContext, data: &mut crate::aot::replay::Data) {
    *context = FunctionBuilderContext::new();
    data.forget_symbols();
}

fn emit_function(
    module: &Module<'_>,
    data: &mut crate::aot::replay::Data,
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
    data: &mut crate::aot::replay::Data,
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
    quench_layers::engine::closed_code::declare_roots(&mut builder, module.pointer);
    let mut quiet = module.quiet.borrow_mut();
    if builder.has_safepoint() {
        quiet.remove(index as usize);
    } else {
        quiet.checked_insert(index as usize);
    }
    drop(quiet);
    builder.finalize(module.frontend);
    Ok((function, provenance))
}
