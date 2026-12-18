#![deny(warnings)]
#![allow(private_interfaces, private_bounds, unused_features)]
// A static image's support leaves out the front end (`source`): the compiler is then unreachable.
#![cfg_attr(not(feature = "source"), allow(dead_code))]
#![feature(rust_preserve_none_cc)]
// The opcode catalog projects known and dynamic indices at compile time.
#![allow(internal_features)]
#![feature(core_intrinsics)]
// Lane handlers dispatch their successor with `become`, so every dispatch is a sibling jump
// whatever the handler body keeps on its stack (`vm::dispatch_fast`).
#![cfg_attr(quench_lane_tail_calls, feature(explicit_tail_calls))]
#![cfg_attr(quench_lane_tail_calls, allow(incomplete_features))]
// `heap::array_proofs` reads its armed pointer as a plain thread-local load on every array
// storage change (`ARMED_PROOFS`).
#![feature(thread_local)]
// Fill Linux pagemap entries directly and expose only initialized bytes.
#![cfg_attr(all(target_os = "linux", target_arch = "x86_64"), feature(core_io_borrowed_buf, read_buf_at))]
// Staged rows mark their branch closures `#[inline]`, so the interpreter's stage runs them
// in place: a closure is one instantiation per crate, which another unit only calls.
#![feature(stmt_expr_attributes)]

#[doc(hidden)]
pub mod execution_interrupt;
#[cfg(any(test, feature = "test-support"))]
pub mod test_support;
/// Numeric facts shared by the runtime and its hosts.
pub mod units {
    pub use quench_temporal::units::*;
    /// The most elements an array holds: its length is a `u32`.
    pub const MAX_ARRAY_LENGTH: usize = u32::MAX as usize;
    pub use crate::integer_conversion::{
        relative_index, to_index, to_integer_or_infinity, to_length,
    };
    pub use crate::value::number_to_i32 as to_int32;
    pub use crate::value::number_to_u32 as to_uint32;
    pub const MILLISECONDS_PER_SECOND: f64 = 1_000.0;
    pub const BINARY_RADIX: u32 = 2;
    pub const OCTAL_RADIX: u32 = 8;
    pub use quench_layout::hex::{HEXADECIMAL_RADIX, hex_value};
    /// The hexadecimal digits that spell one byte.
    pub const HEX_DIGITS_PER_BYTE: usize = (u8::BITS / HEXADECIMAL_RADIX.ilog2()) as usize;
    /// A fraction's scale as a percentage.
    pub const PERCENT: f64 = 100.0;
    pub use crate::line_terminators::{CARRIAGE_RETURN, LINE_FEED};
    pub use crate::number_format::{FIXED_EXPONENTIAL_FROM, HALF_DIGIT};
    /// English month and weekday abbreviations (`Date.prototype.toString`, `util.log`, Intl's
    /// fallback locale), January and Sunday first.
    pub const MONTH_ABBREVIATIONS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    pub const WEEKDAY_ABBREVIATIONS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
}

/// JavaScript property names the runtime and its hosts both spell.
pub mod property_names {
    pub const LENGTH: &str = "length";

    pub use crate::const_text::same_text;
}

/// Private-member and foreign-receiver TypeError wording shared with host builtin modules.
pub mod private_refusals {
    pub use crate::vm::private_slots::refusals::{
        receiver_instance_message, undeclared_private_read_message,
    };
}

pub use execution_interrupt::ExecutionInterrupt;
#[cfg(unix)]
pub use vm::NativeFaultHandler;
pub use vm::value_serializer::DESERIALIZATION_ERROR;
#[doc(hidden)]
pub mod bigint;
#[doc(hidden)]
pub mod bitset;
#[doc(hidden)]
pub mod bytecode;
#[doc(hidden)]
pub mod code_dependencies;
#[doc(hidden)]
pub mod compile;
#[doc(hidden)]
pub mod dataflow;
mod delegate;
#[doc(hidden)]
pub mod dense_map;
pub mod fibonacci;
#[doc(hidden)]
pub use quench_layout::float_layout;
pub mod fnv;
#[doc(hidden)]
pub mod folded_roots;
#[doc(hidden)]
#[cfg(feature = "test-support")]
pub mod heap;
#[doc(hidden)]
#[cfg(not(feature = "test-support"))]
pub(crate) mod heap;
#[doc(hidden)]
pub mod jit_mode;
/// What the runtime's library layers may name of the heap (`library_surface`).
pub mod library_surface;
/// What the tier crates may name of the heap (`tier_surface`).
pub mod tier_surface;
#[doc(hidden)]
pub mod webs;
mod entry_runtime;
pub use entry_runtime::{ClosedScalarAttempt, EntryRuntime, PreparedProgram, Teardown};
pub use jit_mode::DepthCap;
pub mod clock;
pub mod experiments;
mod const_text;
#[doc(hidden)]
pub mod host;
#[doc(hidden)]
pub mod integer_conversion;
#[doc(hidden)]
pub mod module_identity;
/// `toFixed` and `toPrecision` text, shared with `quench-layout` and the AOT image.
pub(crate) use quench_layout::{line_terminators, number_format, number_radix, number_shortest};
pub use number_format::inspect_number;
#[doc(hidden)]
pub mod number_to_string;
#[doc(hidden)]
pub mod proc_maps;
mod prefetch;
pub mod snapshot;
#[doc(hidden)]
pub mod staged;
pub mod string_patterns;
pub mod trace;
#[doc(hidden)]
pub mod typed_ir;
pub use quench_stack as stack;
pub use quench_stack::projection;
#[doc(hidden)]
pub mod unicode;
#[doc(hidden)]
pub mod value;
#[doc(hidden)]
pub mod value_vec;
#[doc(hidden)]
pub mod vm;
pub use vm::builtin_table::{BuiltinFamilies, BuiltinTable};
#[doc(hidden)]
pub mod wasm;

pub mod wire;
pub use wasm::{
    WasmBinding, WasmBindingType, WasmCallableType, WasmConstantExpression, WasmCustomSection,
    WasmData, WasmDataMode, WasmElement, WasmElementItems, WasmElementMode, WasmExport,
    WasmFunction, WasmFunctionBody, WasmFunctionImport, WasmGlobal, WasmGlobalInitializer,
    WasmI32Function, WasmImportName, WasmInstance, WasmLayout, WasmLazyBody, WasmLazyCode,
    WasmMemory, WasmModule, WasmReferenceInitializer, WasmReferenceKind, WasmSignature, WasmTable,
    WasmTableInitializer, WasmTag, WasmTrap, WasmType, WasmTypes, WasmValue,
    extern_kind::WasmExternKind,
};

pub use bytecode::{
    KeptBytes, ModuleRequest, ModuleRequestPhase, ResidualProgram,
};
pub use snapshot::MappedImage;
/// Lets this binary compile source after load (`compile::source_routes`).
pub use compile::source_routes::enable as enable_dynamic_source;
pub use compile::{CheckedParameters, ParameterSite};
pub use compile::{Diagnostic, Engine};
pub use heap::{HeapMemoryComposition, MemoryPolicy, RootId, double_word};
pub use host::{
    CallbackSurface, CapabilityId, Host, HostContext, HostExecutionContext, HostGlobal,
    HostIntrinsic, HostProfile, ModuleLoadError, ModuleLoadErrorKind, ModuleSource, SystemHost, WasmFrontend,
    WasmHostFunctionId, WasmHostValue,
};
pub use module_identity::normalized_text as normalized_module_name;
pub use stack::{STACK_BUDGET_BYTES, STACK_HEADROOM_BYTES, WORKER_STACK_SIZE};
pub use value::Value;
pub use vm::AheadImages;
pub use vm::tier_events::{Event as TierEvent, TierEvents};
pub use vm::wasm_js::enable_wasm_js;
pub use vm::{
    CompileFailureKind, ExecutionMode, HostObjectRead, JsError, SerializedValue, SharedWireInput,
    ValueDeserializer, ValueSerializer, WIRE_FORMAT_VERSION, WireInput, WireOutput,
    local_timezone_changed, write_double, write_raw_bytes, write_uint32, write_uint64,
};

/// Serialized values cross to other agents' threads.
const _: fn() = || {
    fn sendable<T: Send>() {}
    sendable::<SerializedValue>();
};

#[doc(hidden)]
pub mod api;
pub use api::{
    ArrayPrimordial, BoxedBrand, BufferStorage, BuiltinBrand, BuiltinData, CollectionContext,
    CollectionPreview, CompiledScript, CoroutineResume, CoroutineStatus, DescriptorFields,
    DeserializerDelegate, Detach, ErrorSourcePosition, ExecutionRequest, HostCallback,
    HostClosure, HostGlobals, HostRecord, HostFunction, HostFunctionDescriptor, HostFunctionId, HostBinding, HostWeakRoot, IntactBuiltin,
    META_HOOK_COUNT, MetaHook, ModuleAcceptArguments, ModuleAcceptCallback, NativeArithmetic,
    NativeContext, PreparedScript, PromiseRejectionEvent, PromiseSnapshot, RootScopeMark,
    RootedError, RootedIterator, Runtime, RuntimeError, SerializerDelegate, SourceKind,
    SourceStackFrame, SynchronousModule, UNSETTLED_TOP_LEVEL_AWAIT_EXIT, ValueType, wrapper_origin,
};

#[cfg(any(test, feature = "test-support"))]
#[doc(hidden)]
pub mod test_host;
#[cfg(test)]
mod fixture_tests;

pub mod owned_clone;

pub mod shared_backing;

#[cfg(feature = "native-execution")]
pub use bytecode::{
    NATIVE_JS_ABI_SYMBOL, NATIVE_JS_IMAGE_HEADER_WORDS, NATIVE_JS_LANE_HELPERS_SYMBOL,
    NATIVE_JS_OPERATION_PREFIX, NativeProgramNamespace,
};
pub use vm::{IsaBaseline, NativeTarget};
#[cfg(feature = "native-execution")]
pub use vm::{
    NativeJsOperands, define_lane_helper_symbols,
    engine_types::{
        NativeJsOperationEntry, NativeJsProgram, NativeJsPublicationCounts, NativeProgramResolver,
    },
    native_js_lane_helpers, native_js_operation_entry, native_js_operation_entry_for,
};

pub use compile::{
    DynamicFunctionKind, GLOBAL_SCRIPT_GOAL, GLOBAL_SCRIPT_SOURCE_NAME, HostScriptOptions,
    STATIC_MODULE_GOAL, STATIC_TYPESCRIPT_MODULE_GOAL,
};
pub use compile::{NativeJsCompiler, NativeSourceCompilation, NativeSourceKey, SourceDemands};

/// Ordinary builds (with the lane interpreter or JIT) support dynamic execution.
/// Execution-only native support (a static AOT image's, built without `lane`) requires
/// linked code and archived records.
pub const DYNAMIC_EXECUTION_ENABLED: bool = cfg!(feature = "lane");

/// Whether this build requires linked native code and archived program facts.
pub const NATIVE_SUPPORT_IS_EXECUTION_ONLY: bool = !DYNAMIC_EXECUTION_ENABLED;

#[cfg(feature = "native-execution")]
pub use host::NativeSourceError;

#[doc(hidden)]
pub mod native_image;
#[cfg(feature = "native-execution")]
pub use native_image::NativeImageSupport;

pub mod native_link;

// Library tests run with the intl layer compiled in as a module, which defines the entries the
// core links (`layer_hooks`): the layer names this crate `quench_runtime` and its own root
// `crate`, so both resolve here (`quench-layers` links the layer crates into every other build).
// The engine layer is not mounted: the core's tests that run programs live in its `core_tests`.
#[cfg(test)]
extern crate self as quench_runtime;
// The layer's modules are public here as in its own crate, so its prelude re-exports them.
#[cfg(test)]
#[path = "../../quench-runtime-intl/src/lib.rs"]
pub mod intl_layer;
#[cfg(test)]
pub use intl_layer::*;

/// A literal property name resolved at compile time (`static_name!("length")`), or a name
/// the host computes at run time, which converts through `From<&str>`.
pub use vm::static_atoms::PropertyName;

#[doc(hidden)]
pub use vm::static_atoms::__static_atom;

/// The `Atom` of a literal that is a static atom, resolved at compile time: the name must be in
/// the static list.
#[macro_export]
macro_rules! static_atom {
    ($name:literal) => {
        const { $crate::__static_atom($name) }
    };
}

/// `PropertyName` of a literal that is a static atom: the name must be in the static list.
#[macro_export]
macro_rules! static_name {
    ($name:literal) => {
        const { $crate::PropertyName::__static($name) }
    };
}
