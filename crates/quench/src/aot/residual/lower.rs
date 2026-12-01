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
    emit_native_module_for, NativeData, NativeFunction, NATIVE_FUNCTION_NAMESPACE,
};
use quench_runtime::vm::jit_backend::NativeTarget;
use quench_runtime::ResidualProgram;
use std::collections::BTreeMap;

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
pub(super) const EDGES: [(&str, &[T], &[T]); 18] = [
    ("quench_ignore_sigpipe", &[], &[]),
    ("quench_argument_count", &[], &[T::I32]),
    ("quench_argument", &[T::F64, T::P, T::P, T::P], &[T::P]),
    ("quench_string_number", &[T::P, T::P], &[T::F64]),
    ("quench_line_text", &[T::P, T::P], &[]),
    ("quench_line_integer", &[T::I64], &[]),
    ("quench_line_space", &[], &[]),
    ("quench_line_end", &[], &[]),
    ("quench_arena_allocate", &[T::P], &[T::P]),
    ("quench_arena_mark", &[], &[T::P]),
    ("quench_arena_release", &[T::P], &[]),
    ("quench_array_push", &[T::P, T::I64], &[T::I32]),
    ("quench_array_push_number", &[T::P, T::F64], &[T::I32]),
    ("quench_time_value", &[], &[T::F64]),
    ("quench_math_log", &[T::F64], &[T::F64]),
    ("quench_math_pow", &[T::F64, T::F64], &[T::F64]),
    ("quench_number_fixed", &[T::F64, T::I32, T::P], &[T::P]),
    ("quench_number_precision", &[T::F64, T::I32, T::P], &[T::P]),
];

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
    ArenaMark,
    ArenaRelease,
    ArrayPush,
    ArrayPushNumber,
    TimeValue,
    MathLog,
    MathPow,
    NumberFixed,
    NumberPrecision,
}

/// The ABI type of numeric rank `rank` (`Val::rank`).
pub(super) fn rank_type(rank: u8) -> ir::Type {
    if rank == super::kinds::RANK_INT32 {
        types::I32
    } else {
        types::F64
    }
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
        let abi = |value: &Val| -> Result<Option<T>, String> {
            match value {
                Val::Argument | Val::Bytes | Val::Concat(_) | Val::Top | Val::Method(_) => {
                    Err(format!("function {index} passes {value:?}"))
                }
                value if value.is_pointer() => Ok(Some(T::P)),
                Val::Boolean => Ok(Some(T::I8)),
                value => Ok(value
                    .held_rank()
                    .map(|rank| [T::I32, T::I64, T::F64][usize::from(rank)])),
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
        Ok(self.signature(&params, &returns.into_iter().collect::<Vec<_>>()))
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
    let (functions, records, provenance) = functions(program, analysis, entry_path, &*isa)?;
    Ok((
        emit_native_module_for("quench_residual_image", functions, records, target)?,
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
) -> Result<(Vec<NativeFunction>, Vec<NativeData>, Provenance), String> {
    let mut module = Module {
        program,
        analysis,
        declared: vec![None; analysis.functions.len()],
        call_conv: isa.default_call_conv(),
        pointer: isa.pointer_type(),
        entry_path: entry_path.as_bytes().to_vec(),
        frontend: isa.frontend_config(),
    };
    let reached: Vec<(u32, &FunctionKinds)> = analysis
        .functions
        .iter()
        .enumerate()
        .filter_map(|(index, kinds)| Some((index as u32, kinds.as_ref()?)))
        .collect();
    for (order, (index, kinds)) in reached.iter().enumerate() {
        let signature = module.function_signature(*index, kinds)?;
        module.declared[*index as usize] = Some(((EDGES.len() + order) as u32, signature));
    }
    let mut functions: Vec<NativeFunction> = EDGES
        .iter()
        .map(|(name, params, returns)| NativeFunction::Import {
            name: (*name).to_owned(),
            signature: module.signature(params, returns),
        })
        .collect();
    let mut data = crate::aot::replay::Data::default();
    let mut context = FunctionBuilderContext::new();
    let mut provenance = Provenance::default();
    for (index, kinds) in &reached {
        let (declared, signature) = module.declaration(*index)?.clone();
        let name = ir::UserFuncName::user(NATIVE_FUNCTION_NAMESPACE, declared);
        let mut function = ir::Function::with_name_signature(name, signature);
        let mut builder = FunctionBuilder::new(&mut function, &mut context);
        provenance +=
            super::emit::Emitter::new(&module, &mut data, &mut builder, *index, kinds)?.run()?;
        builder.finalize(module.frontend);
        let symbol = if *index == analysis.entry {
            "main".to_owned()
        } else {
            format!("quench_residual_function_{index}")
        };
        functions.push(NativeFunction::Definition {
            name: symbol,
            function,
        });
    }
    Ok((functions, data.records, provenance))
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
    /// A boolean in a frame slot.
    Boolean(usize),
    /// Element `index` of the array literal at `pc`, built once per entry of this function: the
    /// value its definition stored, held in a variable of the element's kind (rank, or 0xff for a pointer).
    Element(u32, usize, u8),
    /// The arena mark of a function that owns its objects.
    Mark,
    /// A bound closure's maker's environment record, its first parameter (`Facts::bound`).
    Environment,
    /// The environment record a function keeps (`Facts::records`), allocated at its entry.
    Record,
}

/// The rank byte of a pointer element (`Key::Element`).
pub(super) const POINTER_ELEMENT: u8 = u8::MAX;

/// The variables of one function, declared on first use with their type.
pub(super) struct Variables {
    map: BTreeMap<Key, Variable>,
    pointer: ir::Type,
}

impl Variables {
    pub(super) fn new(pointer: ir::Type) -> Self {
        Self {
            map: BTreeMap::new(),
            pointer,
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
                Key::Bytes(_)
                | Key::Length(_)
                | Key::PieceBytes(..)
                | Key::PieceLength(..)
                | Key::Pointer(_)
                | Key::This
                | Key::Mark
                | Key::Environment
                | Key::Record => pointer,
            };
            builder.declare_var(ty)
        })
    }
}
