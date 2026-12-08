//! A residual program's object (`aot::residual`): each function its entry reaches, lowered
//! from its bytecode over the kinds the analysis solved (`kinds`), as one Cranelift function
//! whose registers are variables of their kind, and calls of the support object's edge rows
//! (`replay_support/edges.rs`) where a value crosses the edge. Function 0 is the image's `main`.
use super::emit::Provenance;
use super::kinds::{Analysis, FunctionKinds, Val};
use quench_layers::engine::closed_code::frontend::{
    FunctionBuilder, FunctionBuilderContext, Variable,
};
use quench_layers::engine::closed_code::ir::{self, types, AbiParam, TargetIsa};
use quench_layers::engine::{
    emit_native_module_with_sites, NativeData, NativeFunction, NATIVE_FUNCTION_NAMESPACE,
};
use quench_runtime::vm::jit_backend::NativeTarget;
use quench_runtime::ResidualProgram;
use std::collections::{BTreeMap, BTreeSet};

/// The ABI types an edge row takes: `P` a pointer.
#[derive(Clone, Copy)]
pub(super) enum T {
    /// A boolean byte.
    I8,
    I32,
    I64,
    F64,
    P,
}

/// The support object's edge rows the lowering may call, in declaration order (`Edge`).
pub(super) const EDGES: [(&str, &[T], &[T]); 43] = [
    ("quench_ignore_sigpipe", &[], &[]),
    ("quench_argument_count", &[], &[T::I32]),
    ("quench_argument", &[T::F64, T::P, T::P, T::P], &[T::P]),
    ("quench_string_number", &[T::P, T::P], &[T::F64]),
    ("quench_line_text", &[T::P, T::P], &[]),
    ("quench_line_integer", &[T::I64], &[]),
    ("quench_line_space", &[], &[]),
    ("quench_line_end", &[], &[]),
    ("quench_arena_allocate", &[T::P], &[T::P]),
    ("quench_region_allocate", &[T::P], &[T::P]),
    ("quench_arena_mark", &[], &[T::P]),
    ("quench_arena_release", &[T::P], &[]),
    ("quench_array_push", &[T::P, T::I64], &[T::I32]),
    ("quench_array_push_number", &[T::P, T::F64], &[T::I32]),
    ("quench_time_value", &[], &[T::F64]),
    ("quench_math_log", &[T::F64], &[T::F64]),
    ("quench_math_pow", &[T::F64, T::F64], &[T::F64]),
    ("quench_number_remainder", &[T::F64, T::F64], &[T::F64]),
    ("quench_number_fixed", &[T::F64, T::I32, T::P], &[T::P]),
    ("quench_number_precision", &[T::F64, T::I32, T::P], &[T::P]),
    ("quench_number_radix", &[T::F64, T::I32, T::P], &[T::P]),
    ("quench_sites", &[T::P, T::P], &[]),
    ("quench_throw", &[T::P], &[]),
    ("quench_text_begin", &[], &[]),
    ("quench_text_bytes", &[T::P, T::P], &[]),
    ("quench_text_integer", &[T::I64], &[]),
    ("quench_text_end", &[T::P], &[T::P]),
    ("quench_line_number", &[T::F64], &[]),
    ("quench_text_number", &[T::F64], &[]),
    ("quench_text_string", &[], &[T::P]),
    ("quench_array_reserve", &[T::P, T::I64, T::I64, T::I64], &[]),
    ("quench_input_line", &[], &[T::P, T::I64]),
    ("quench_withhold", &[], &[]),
    ("quench_restart", &[T::I64], &[]),
    ("quench_strings_equal", &[T::P, T::P], &[T::I8]),
    ("quench_regexp_find", &[T::I64, T::P, T::P, T::P, T::I32], &[T::I32]),
    (
        "quench_regexp_replace",
        &[T::I64, T::P, T::P, T::P, T::P],
        &[T::I32],
    ),
    ("quench_regexp_reset", &[T::I64], &[]),
    ("quench_text_substring", &[T::P, T::I32, T::I32], &[T::I8]),
    ("quench_string_units", &[T::P], &[T::I32]),
    ("quench_string_unit", &[T::P, T::I32], &[T::I32]),
    ("quench_input_read", &[T::P, T::I64], &[T::I64]),
    (
        "quench_input_line_end",
        &[T::P, T::I64, T::I64, T::P, T::P],
        &[T::I32],
    ),
];

/// The import index of the bump record (`host::BUMP_SYMBOL`), the one support symbol past the edge rows the residual
/// takes the address of rather than calls; the reached functions are declared after it.
pub(super) const BUMP_IMPORT: u32 = EDGES.len() as u32;
const DEFINED_FROM: usize = BUMP_IMPORT as usize + 1;

/// An edge row by its index in `EDGES`.
#[derive(Clone, Copy)]
pub(super) enum Edge {
    IgnoreSigpipe,
    ArgumentCount,
    Argument,
    StringNumber,
    LineText,
    LineInteger,
    LineSpace,
    LineEnd,
    ArenaAllocate,
    /// A new object's memory in the open region of a function whose objects die when it returns
    /// (`arena::quench_region_allocate`): never null, never collects.
    RegionAllocate,
    ArenaMark,
    ArenaRelease,
    ArrayPush,
    ArrayPushNumber,
    TimeValue,
    MathLog,
    MathPow,
    NumberRemainder,
    NumberFixed,
    NumberPrecision,
    NumberRadix,
    /// Registers the site table (`unwind::register`) and the collector's roots: the entry's frame and the root table.
    Sites,
    /// Throws an error record (`unwind::throw`): it returns to a handler, never to its call.
    Throw,
    /// An error's message, built as a line is (`edges::quench_text_*`).
    TextBegin,
    TextBytes,
    TextInteger,
    TextEnd,
    /// `Number::toString` of a binary64, appended to the line or the message.
    LineNumber,
    TextNumber,
    /// Ends the text as a string value (`kinds::Val::Str`).
    TextString,
    /// Grows a growing array to hold a store at a key past its length (an indexed store's edge).
    ArrayReserve,
    /// Standard input's next line: its UTF-16 units' address (null past the last) and count (`input::quench_input_line`).
    InputLine,
    /// Withholds the image's output until it ends (`fallback::quench_withhold`): the entry's first call where the image
    /// checks a fact its analysis assumed.
    Withhold,
    /// Starts the process again as the engine's run (`fallback::quench_restart`): an assumed fact failed its check.
    /// It never returns.
    Restart,
    /// Whether two string values are equal (`text::quench_strings_equal`), as a byte.
    StringsEqual,
    /// A literal's matcher run over an ASCII subject (`regexp_edges::quench_regexp_find`): a `regexp` status.
    RegExpFind,
    /// A literal's `replace` of an ASCII subject into the text (`regexp_edges::quench_regexp_replace`).
    RegExpReplace,
    /// A literal's evaluation: a new object of its site, whose `lastIndex` is 0 (`regexp_edges::quench_regexp_reset`).
    RegExpReset,
    /// `substring` of a string value written into the text, as a byte: whether it served the string
    /// (`string_slice_edges::quench_text_substring`).
    TextSubstring,
    /// The UTF-16 unit count of a string past ASCII (`string_slice_edges::quench_string_units`).
    StringUnits,
    /// The UTF-16 unit of a string past ASCII at an index, or `NO_UNIT` (`string_slice_edges::quench_string_unit`).
    StringUnit,
}

impl Edge {
    /// Whether a call of the edge row comes back: `Restart` starts the process again as the engine's run, so nothing
    /// past its call reads what the call may have changed (`Emitter::edge_call`).
    pub(super) const fn returns(self) -> bool {
        !matches!(self, Edge::Restart)
    }

    /// Whether the edge row may collect (`replay_support::collector`): it makes a new object, so a call of it is a
    /// safepoint. A row that only grows a buffer (an array's values, a message's text) allocates without collecting:
    /// what growth leaves behind is at most what the buffer holds, and the next new object collects it.
    pub(super) const fn collects(self) -> bool {
        matches!(
            self,
            Edge::ArenaAllocate
                | Edge::NumberFixed
                | Edge::NumberPrecision
                | Edge::NumberRadix
                | Edge::TextString
        )
    }
}

/// The rows a residual function calls only on a rare path (an array's growth past its length), through a trampoline
/// each (`replay_support::preserving`) that keeps every register and takes the row's integer arguments as a frame
/// record behind one pointer (`closed_code::call`): the call clobbers nothing and fixes one register, so the values a
/// hot loop keeps live across the rare path stay in registers on every iteration. x86-64 alone has the trampolines.
const PRESERVING: [Edge; 1] = [Edge::ArrayReserve];
/// The suffix of a preserving row's trampoline symbol: the row's own symbol, then this.
const PRESERVING_SUFFIX: &str = "_preserving";
/// The Cranelift ISA (`TargetIsa::name`) whose images link the trampolines: x86-64's.
const PRESERVING_ISA: &str = "x64";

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
    /// Whether the target has the preserving rows' trampolines (`PRESERVING_ISA`).
    pub(super) preserving: bool,
    pub(super) pointer: ir::Type,
    pub(super) entry_path: Vec<u8>,
    pub(super) frontend: ir::TargetFrontendConfig,
    /// Per function, whether it may collect (`collects`): true until it is emitted and found not to.
    pub(super) collects: std::cell::RefCell<Vec<bool>>,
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
    /// with every register kept (`PRESERVING`), where the target has them.
    pub(super) fn edge_import(&self, index: usize) -> (String, ir::Signature) {
        let (name, params, returns) = EDGES[index];
        let mut signature = self.signature(params, returns);
        if !(self.preserving && PRESERVING.iter().any(|edge| *edge as usize == index)) {
            return (name.to_owned(), signature);
        }
        signature.call_conv = ir::CallConv::PreserveAll;
        signature.params = vec![ir::AbiParam::new(self.pointer)];
        (format!("{name}{PRESERVING_SUFFIX}"), signature)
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
        // A string's bytes pass as their address and length (`Held::Bytes`).
        let abi = |value: &Val| -> Result<Vec<T>, String> {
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
        };
        // A bound closure's maker's record first (`Facts::bound`), then an object `this`, then its parameters.
        let environment = self.analysis.facts.bound(index).then_some(T::P);
        let this = kinds.this.is_pointer().then_some(T::P);
        let params = kinds
            .params
            .iter()
            .map(abi)
            .collect::<Result<Vec<_>, _>>()?;
        let returns = abi(&kinds.returns)?;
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
    let definition = |_, name, function| Ok(NativeFunction::Definition { name, function });
    let (mut functions, defined, records, sites, provenance) =
        functions(program, analysis, entry_path, &*isa, definition)?;
    functions.extend(defined);
    Ok((
        emit_native_module_with_sites("quench_residual_image", functions, records, target, sites)?,
        provenance,
    ))
}

/// A program's functions: the support object's edge rows as imports (`EDGES`), then what `define` made of each
/// reached function, by declaration index after them; the data they address, the site table's record, and where
/// their instructions came from.
pub(super) type Functions<T> = (Vec<NativeFunction>, Vec<T>, Vec<NativeData>, Option<usize>, Provenance);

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
        preserving: isa.name() == PRESERVING_ISA,
        pointer: isa.pointer_type(),
        entry_path: entry_path.as_bytes().to_vec(),
        frontend: isa.frontend_config(),
        collects: std::cell::RefCell::new(vec![true; analysis.functions.len()]),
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
    let mut data = crate::aot::replay::Data::default();
    let (defined, provenance) = define_functions(&module, &mut data, &reached, define)?;
    data.finish_roots();
    let sites = data.sites.map(|index| index as usize);
    Ok((functions, defined, data.records, sites, provenance))
}

/// What `define` made of each definition of `reached`, in its order, emitted callees first (`collects::order`), and
/// where their instructions came from. Past the first refusal nothing more is defined: the program declines.
fn define_functions<T>(
    module: &Module<'_>,
    data: &mut crate::aot::replay::Data,
    reached: &[(u32, &FunctionKinds)],
    mut define: impl FnMut(usize, String, ir::Function) -> Result<T, String>,
) -> Result<(Vec<T>, Provenance), String> {
    let mut context = FunctionBuilderContext::new();
    let mut provenance = Provenance::default();
    let mut defined: Vec<Option<T>> = (0..reached.len()).map(|_| None).collect();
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
        if quench_runtime::trace::Channel::AotIr.on() {
            eprintln!("QUENCH_TRACE aot-ir: {name}\n{}", function.display());
        }
        if refusals.is_empty() {
            defined[at] = Some(define(DEFINED_FROM + at, name, function)?);
        }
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
    /// Each innermost loop of the function as `(head, latch)` (`loop_access::innermost_loops`): only inside one does a
    /// header live in variables. An outer loop's body calls (navier-stokes' `lin_solve2` calls `set_bnd` per sweep), and
    /// every header reloaded after its calls was a parameter of each loop head around it: eight of them for four arrays
    /// spilled through the whole nest. An inner loop loads its headers where it is entered, once per run of it.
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
    if let Some(collects) = module.collects.borrow_mut().get_mut(index as usize) {
        *collects = builder.has_safepoint();
    }
    builder.finalize(module.frontend);
    Ok((function, provenance))
}
