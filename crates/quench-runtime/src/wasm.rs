//! Wasm operator lowering into the shared residual vocabulary. Binary decoding
//! and module validation belong to quench-wasm, not this execution core.

use crate::bytecode::{
    AtomTable, Constant, Function, ImmediateLayout, Instr, Op, ProgramKind, Register,
    ResidualProgram, WideInstruction,
};
use crate::staged::wasm_emit::{self, Emission, SelectorFamily};
use crate::{Diagnostic, Engine};
use std::rc::Rc;
use wasmparser::{BinaryReaderError, Operator};

mod constant_pool;
use constant_pool::ConstantPool;
mod constant;
pub(crate) mod extern_kind;
pub mod gc;
pub use constant::WasmConstantExpression;
pub(crate) use constant::{WasmArrayInitializer, WasmInitializerEffect};
pub mod tag;
pub use tag::WasmTag;
mod element;
pub use element::{WasmElement, WasmElementItems, WasmElementMode};
pub use table::{WasmTable, WasmTableInitializer};
pub(crate) mod atomic;
mod bindings;
pub mod memory;
pub use bindings::{WasmBinding, WasmBindingType, WasmLayout};
mod wait;
pub const INDEX_GROW_FAILURE: i64 = -1;
pub use memory::{WasmData, WasmDataMode, WasmMemory};
mod assembly;
mod control;
mod inline;
mod validate;
#[cfg(any(test, feature = "test-support"))]
#[quench_macros::test_visible]
pub(crate) use inline::COMPILED_CALLS_KEPT_FOR_TEST;
mod scalar;
mod types;
pub use types::WasmTypes;
pub mod simd;
pub(crate) mod table;
pub use scalar::{CanonicalSignature, ScalarBits, V128_BYTES, WasmSignatures};
pub use scalar::{
    WasmCallableType, WasmFunctionBody, WasmFunctionImport, WasmHostSignature, WasmReferenceKind,
    WasmSignature, WasmType, WasmValue,
};
pub mod conversion;
pub mod float;
pub mod i31;
pub mod integer;
pub(crate) mod numeric;
pub mod reference;
pub mod trap;
use control::{Control, Reachability};
use conversion::ScalarConversionOperator;
use float::{F32BinaryOperator, F32UnaryOperator, F64BinaryOperator, F64UnaryOperator};
use integer::{I32BinaryOperator, I32UnaryOperator, I64BinaryOperator, I64UnaryOperator};
pub use trap::WasmTrap;
mod defined_lowering;
mod engine_lowering;
mod lazy;
mod lowering_operator;
mod lowering_stack;
mod lowering_values;
mod module_methods;
pub(crate) use lazy::WasmLazy;
pub use lazy::{WasmLazyBody, WasmLazyCode};

impl std::fmt::Display for WasmTrap {
    fn fmt(&self, output: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        output.write_str(match self {
            Self::UndefinedElement => "undefined element",
            Self::UninitializedElement => "uninitialized element",
            Self::NullReference => "null reference",
            Self::NullFunctionReference => "null function reference",
            Self::NullArrayReference => "null array reference",
            Self::NullExceptionReference => "null exception reference",
            Self::NullDescriptorReference => "null descriptor reference",
            Self::ArrayTooLarge => "array too large",
            Self::NullStructReference => "null structure reference",
            Self::NullI31Reference => "null i31 reference",
            Self::CastFailure => "cast failure",
            Self::DescriptorCastFailure => "descriptor cast failure",
            Self::IndirectCallTypeMismatch => "indirect call type mismatch",
            Self::OutOfBoundsArray => "out of bounds array access",
            Self::OutOfBoundsTable => "out of bounds table access",
            Self::WaitOnUnsharedMemory => "atomic wait on unshared memory",
            Self::TooManyWaiters => "too many atomic waiters",
            Self::UnalignedAtomic => "unaligned atomic",
            Self::OutOfBoundsMemory => "out of bounds memory access",
            Self::Unreachable => "unreachable",
            Self::CallStackExhausted => "call stack exhausted",
            Self::IntegerDivideByZero => "integer divide by zero",
            Self::IntegerOverflow => "integer overflow",
            Self::InvalidConversionToInteger => "invalid conversion to integer",
        })
    }
}

const ZERO_LOCAL_CONSTANT: u32 = 0;
const VOID_RESULT_CONSTANT: u32 = 1;
/// The shared call ABI carries one Value; additional results need an owned bundle.
pub(crate) const SCALAR_RETURN_ARITY: usize = 1;

#[derive(Clone, Debug)]
pub struct WasmImportName {
    pub index: u32,
    pub module: String,
    pub name: String,
}

pub(crate) fn import_limits_match(
    current: u64,
    maximum: Option<u64>,
    expected_initial: u64,
    expected_maximum: Option<u64>,
) -> bool {
    current >= expected_initial
        && expected_maximum.is_none_or(|expected| maximum.is_some_and(|actual| actual <= expected))
}

/// Static reference expressions shared by table and element initializers.
#[derive(Clone)]
pub enum WasmReferenceInitializer {
    Null,
    Function(u32),
    Expression(WasmConstantExpression),
}

#[quench_macros::test_visible]
/// Shared immutable module facts; a module need not contain any function.
#[derive(Clone)]
pub struct WasmModule {
    pub(crate) program: Rc<ResidualProgram>,
    pub(crate) signatures: Rc<WasmSignatures>,
    pub(crate) globals: Rc<[WasmGlobal]>,
    pub(crate) memories: Rc<[WasmMemory]>,
    pub(crate) data: Rc<[WasmData]>,
    pub(crate) tables: Rc<[WasmTable]>,
    pub(crate) elements: Rc<[WasmElement]>,
    pub(crate) tags: Rc<[WasmTag]>,
    pub(crate) start: Option<u32>,
    pub(crate) exports: Rc<[WasmExport]>,
    /// The custom sections in module order, for `WebAssembly.Module.customSections`.
    pub(crate) custom_sections: Rc<[WasmCustomSection]>,
}

/// One custom section: its name and contents.
#[derive(Clone, Debug)]
pub struct WasmCustomSection {
    pub name: Rc<str>,
    pub bytes: Rc<[u8]>,
}

/// A typed entry derived from a module's canonical signature table.
#[quench_macros::test_visible]
#[derive(Clone)]
pub struct WasmFunction {
    pub(crate) module: WasmModule,
    pub(crate) entry: u32,
}

/// Validated global facts; runtime identity belongs to the instance's global cell.
#[derive(Clone, Debug)]
pub struct WasmGlobal {
    pub initial: WasmGlobalInitializer,
    pub mutable: bool,
}

/// Static values, imported bindings and ordered immutable dependencies.
#[derive(Clone, Debug)]
pub enum WasmGlobalInitializer {
    Expression(WasmConstantExpression),
    Import { ty: WasmType, name: WasmImportName },
}

impl From<WasmValue> for WasmGlobalInitializer {
    fn from(value: WasmValue) -> Self {
        Self::Expression(value.into())
    }
}

impl WasmGlobal {
    pub fn import(&self) -> Option<&WasmImportName> {
        match &self.initial {
            WasmGlobalInitializer::Import { name, .. } => Some(name),
            _ => None,
        }
    }

    /// The declaration contract owns the expected type, independently of runtime values.
    pub fn value_type(globals: &[Self], index: usize) -> Option<WasmType> {
        Some(match &globals.get(index)?.initial {
            WasmGlobalInitializer::Expression(expression) => expression.value_type(),
            WasmGlobalInitializer::Import { ty, .. } => *ty,
        })
    }
}

/// Derive host lookup names from the authoritative resource declarations.
/// Each import with the kind of external value it requires.
fn import_names<'a>(
    functions: &'a [scalar::CallableImport],
    globals: &'a [WasmGlobal],
    memories: &'a [WasmMemory],
    tables: &'a [WasmTable],
    tags: &'a [WasmTag],
) -> impl Iterator<Item = (&'a WasmImportName, wasmparser::ExternalKind)> {
    use wasmparser::ExternalKind;
    functions
        .iter()
        .map(|import| (&import.name, ExternalKind::Func))
        .chain(
            globals
                .iter()
                .filter_map(WasmGlobal::import)
                .map(|name| (name, ExternalKind::Global)),
        )
        .chain(
            memories
                .iter()
                .filter_map(|memory| memory.import.as_ref())
                .map(|name| (name, ExternalKind::Memory)),
        )
        .chain(tables.iter().filter_map(|table| match &table.initializer {
            WasmTableInitializer::Import(name) => Some((name, ExternalKind::Table)),
            WasmTableInitializer::Reference(_) => None,
        }))
        .chain(
            tags.iter()
                .filter_map(|tag| tag.import.as_ref())
                .map(|name| (name, ExternalKind::Tag)),
        )
}

/// A module export: its name and what it names in its kind's index space.
#[derive(Clone, Debug)]
pub struct WasmExport {
    pub name: String,
    pub kind: wasmparser::ExternalKind,
    pub index: u32,
}

/// Rooted instance bindings owned by one Runtime. Release with `release_wasm`.
#[quench_macros::test_visible]
pub struct WasmInstance {
    pub(crate) module: WasmModule,
    pub(crate) environment: crate::RootId,
}

/// Compatibility name for the i32-only lowering and execution boundaries.
pub type WasmI32Function = WasmFunction;

impl WasmFunction {
    pub fn residual(&self) -> &ResidualProgram {
        self.module.residual()
    }
    pub fn signature(&self) -> &WasmSignature {
        self.module
            .signatures
            .get(self.entry as usize)
            .expect("checked Wasm entry")
    }

    /// Derive another typed entry without copying the module residual.
    pub fn select_function(&self, index: u32) -> Option<Self> {
        self.module.function(index)
    }
}

#[cfg(test)]
mod tests;
use assembly::finish_wasm_module;
use validate::{
    check_data_segments, check_element_segments, check_import_indices, check_instance_declarations,
};

/// The module state every defined function's lowering reads.
#[derive(Clone, Copy)]
struct ModuleBindings<'a> {
    name: &'a str,
    globals: &'a [WasmGlobal],
    memories: &'a [WasmMemory],
    data: &'a [WasmData],
    tables: &'a [WasmTable],
    elements: &'a [WasmElement],
    tags: &'a [WasmTag],
}

/// The function a lowering produced, with the constants it interned. Its code is shrunk to
/// fit: the lowering grew it by doubling, and the module keeps it for its life.
fn wasm_function(lowering: Lowering<'_>, params: u16) -> (Function, ConstantPool) {
    let Lowering {
        constants,
        code,
        wide,
        registers,
        handlers,
        local_base,
        temporary_base,
        temporary_locals,
        ..
    } = lowering;
    let mut function = Function {
        parent: None,
        name: None,
        inferred_name: None,
        is_arrow: false,
        self_binding_slot: None,
        source_span: None,
        params,
        length: params,
        parameter_end_pc: 0,
        parameter_atoms: vec![].into(),
        rare: None,
        rest: false,
        is_async: false,
        is_generator: false,
        is_class_constructor: false,
        derived_constructor: false,
        constant_fields: Default::default(),
        super_home_atom: None,
        constructible: false,
        class_initializer: false,
        parameter_eval_arguments_error: false,
        unaliased_arguments: false,
        rest_alias: false,
        prototype_unobservable: false,
        arguments_slot: None,
        simple_parameters: true,
        strict: true,
        locals: temporary_base + temporary_locals,
        local_atoms: vec![].into(),
        environment_atoms: vec![].into(),
        selective_capture_slots: None,
        declared_functions: Default::default(),
        declared_captures: Default::default(),
        local_registers: Vec::new().into(),
        inherited_with_scope: false,
        lexical_atoms: vec![].into(),
        name_bindings: Default::default(),
        binding_sites: vec![].into(),
        source_positions: Default::default(),
        environment_clones: vec![].into(),
        code,
        wide,
        registers,
        dispatch: Default::default(),
        decoded: Default::default(),
        plain_locals: Default::default(),
        caches: Default::default(),
        lazy_flags: Default::default(),
        call_plan: Default::default(),
        handlers: handlers.into(),
        register_roots: Default::default(),
        undefined_register: None,
        parameter_registers: local_base,
        initial_register: crate::bytecode::InitialRegister::I32Zero,
    };
    function.shrink_to_fit();
    (function, constants)
}

/// The signature pool a lowering interns into: the module's while it is being lowered,
/// or the finished pool of a module whose functions lower on their first calls, which
/// already holds every type they intern.
enum SignaturePool<'a> {
    Building(&'a mut WasmSignatures),
    Finished(&'a WasmSignatures),
}

impl SignaturePool<'_> {
    fn intern(&mut self, name: &str, ty: WasmCallableType) -> Result<u32, Diagnostic> {
        match self {
            Self::Building(pool) => pool.intern(name, ty),
            Self::Finished(pool) => pool.interned_index(name, ty),
        }
    }
}

impl std::ops::Deref for SignaturePool<'_> {
    type Target = WasmSignatures;

    fn deref(&self) -> &WasmSignatures {
        match self {
            Self::Building(pool) => pool,
            Self::Finished(pool) => pool,
        }
    }
}

struct Lowering<'a> {
    /// Instructions from here on follow the last label, so a later
    /// instruction may fuse into them without a jump landing between.
    fusion_floor: usize,
    signatures: SignaturePool<'a>,
    globals: &'a [WasmGlobal],
    memories: &'a [WasmMemory],
    data: &'a [WasmData],
    tables: &'a [WasmTable],
    elements: &'a [WasmElement],
    tags: &'a [WasmTag],
    /// The layout of the instance environment the lowered code reads (`ModuleBindings::layout`).
    layout: WasmLayout,
    handlers: Vec<crate::bytecode::Handler>,
    name: &'a str,
    locals: u16,
    // Frame slots for exception payloads and saved block inputs start here:
    // after the Wasm locals, or at zero when those live in registers.
    temporary_base: u16,
    temporary_locals: u16,
    // Prologue-loaded binding register per memory used by direct accesses.
    memory_registers: Vec<Option<Register>>,
    // Prologue-loaded binding register per global the body reads or writes, by global index.
    global_registers: Vec<(u32, Register)>,
    // First register of the Wasm locals when they live in frame registers.
    local_base: Option<Register>,
    // Operand-stack positions whose value is still a local register or a
    // constant, by position; materialized only when a reader needs the slot.
    aliases: Vec<Option<Alias>>,
    // The instruction this operator emitted for the operand-stack top.
    producer: Option<(usize, Register)>,
    // `producer` as left by the previous operator.
    previous: Option<(usize, Register)>,
    code: Vec<Instr>,
    wide: Vec<WideInstruction>,
    constants: ConstantPool,
    // The program's constants a settled `constants` indexes (empty while compiling).
    settled_constants: &'a [Constant],
    depth: Register,
    registers: u16,
    controls: Vec<Control>,
    path: Reachability,
}

/// An operand-stack value not yet copied into its position's register.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Alias {
    Local(Register),
    I32(i32),
    /// An i64 constant small enough to be an operator's 16-bit constant operand.
    I64(i16),
}

/// Locals live in frame registers while the whole register file stays small.
const MAX_REGISTER_LOCALS: usize = 4096;

#[derive(Clone, Copy)]
enum WasmCallTarget {
    Known(u16),
    Reference(Register),
}
