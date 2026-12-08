#![deny(warnings)]
// The v2-merged sync left items both sides added in different places, one copy unused, and AOT items
// named in wider interfaces than their types: allowed until the merge's dead copies are removed.
#![allow(dead_code, private_interfaces, private_bounds, unused_features)]
#![feature(rust_preserve_none_cc)]
// Lane handlers dispatch their successor with `become`, so every dispatch is a sibling jump
// whatever the handler body keeps on its stack (`vm::dispatch_fast`).
#![cfg_attr(quench_lane_tail_calls, feature(explicit_tail_calls))]
#![cfg_attr(quench_lane_tail_calls, allow(incomplete_features))]
// `heap::array_proofs` reads its armed pointer as a plain thread-local load on every array
// storage change (`ARMED_PROOFS`).
#![feature(thread_local)]
// Staged rows mark their branch closures `#[inline]`, so the interpreter's stage runs them
// in place: a closure is one instantiation per crate, which another unit only calls.
#![feature(stmt_expr_attributes)]
// `vm::wtf16::native_string` proves where a shared string record keeps its handle by the compiler's
// own layout of `Repr::Shared`.
#![feature(offset_of_enum)]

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
    pub const DECIMAL_RADIX: u32 = 10;
    pub const HEXADECIMAL_RADIX: u32 = 16;
    /// A fraction's scale as a percentage.
    pub const PERCENT: f64 = 100.0;
    pub use crate::line_terminators::{CARRIAGE_RETURN, LINE_FEED};
    pub use crate::number_format::HALF_DIGIT;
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
#[doc(hidden)]
pub mod dense_map;
#[doc(hidden)]
pub mod float_layout;
#[doc(hidden)]
pub mod folded_roots;
#[doc(hidden)]
#[cfg(feature = "test-support")]
pub mod heap;
#[doc(hidden)]
#[cfg(not(feature = "test-support"))]
pub(crate) mod heap;
#[cfg_attr(
    not(all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    )),
    allow(dead_code)
)]
#[doc(hidden)]
pub mod jit_coverage;
#[doc(hidden)]
pub mod jit_mode;
/// What the runtime's library layers may name of the heap (`library_surface`).
pub mod library_surface;
#[doc(hidden)]
pub mod liveness;
/// What the tier crates may name of the heap (`tier_surface`).
pub mod tier_surface;
#[doc(hidden)]
pub mod webs;
pub use jit_mode::JitMode;
pub mod clock;
mod const_text;
mod fact_stats;
pub mod fallback;
#[doc(hidden)]
pub mod host;
#[doc(hidden)]
pub mod integer_conversion;
mod line_terminators;
pub mod magic_comment;
#[cfg(any(feature = "profile-memory", feature = "profile-allocator"))]
#[doc(hidden)]
pub mod memory_edge;
#[doc(hidden)]
pub mod module_identity;
/// `toFixed` and `toPrecision` text, shared with the AOT image.
mod number_format;
/// `Number::toString(number, radix)` text, shared with the AOT image.
mod number_radix;
/// Number::toString's layout, shared with the AOT image, and the image's shortest digits, which the VM writes by
/// Ryu instead (faster, and a crate the image cannot link): its tests check the two agree.
#[cfg_attr(not(test), allow(dead_code))]
mod number_shortest;
#[doc(hidden)]
pub mod number_to_string;
#[doc(hidden)]
pub mod profile;
#[doc(hidden)]
pub mod snapshot;
#[doc(hidden)]
pub mod staged;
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
    FlowFunction, FlowInstruction, KeptBytes, ModuleRequest, ModuleRequestPhase, ResidualProgram,
    set_record_built, set_record_read,
};
/// Lets this binary compile source after load (`compile::source_routes`).
pub use compile::source_routes::enable as enable_dynamic_source;
pub use compile::{CheckedParameters, ParameterSite};
pub use compile::{CompilePhase, Diagnostic, Engine, set_compile_phase_boundary};
pub use heap::layouts::fixed_table_range as fixed_layout_table_range;
pub use heap::{
    HeapMemoryComposition, MemoryPolicy, RootId, double_read_run, double_stores_present,
    double_word, double_write_run, memory_mix_has, word_read_run, word_stores_present,
};
pub use host::{
    CapabilityId, Host, HostContext, HostExecutionContext, HostGlobal, ModuleLoadError,
    ModuleLoadErrorKind, ModuleSource, SystemHost, WasmFrontend, WasmHostFunctionId, WasmHostValue,
};
#[cfg(any(feature = "profile-memory", feature = "profile-allocator"))]
pub use memory_edge::report_allocator_memory;
pub use module_identity::normalized_text as normalized_module_name;
pub use snapshot::{SnapshotReader, SnapshotWriter};
pub use stack::{STACK_BUDGET_BYTES, STACK_HEADROOM_BYTES, WORKER_STACK_SIZE};
pub use value::Value;
pub use vm::AheadImages;
pub use vm::layer_hooks::install_intl;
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
    BufferStorage, BuiltinBrand, BuiltinData, CollectionContext, CollectionPreview, CompiledScript,
    DescriptorFields, DeserializerDelegate, Detach, ErrorSourcePosition, ExecutionRequest,
    HostCallback, HostFunction, HostFunctionDescriptor, HostFunctionId, HostWeakRoot,
    ArrayPrimordial, IntactBuiltin, ModuleAcceptArguments, ModuleAcceptCallback, NativeArithmetic, NativeContext,
    PreparedScript, PromiseRejectionEvent, PromiseSnapshot, RootScopeMark, RootedError,
    RootedIterator, Runtime, RuntimeError, SerializerDelegate, SourceKind, SourceStackFrame,
    SynchronousModule, UNSETTLED_TOP_LEVEL_AWAIT_EXIT, ValueType, wrapper_origin,
};

#[cfg(test)]
#[doc(hidden)]
pub mod cross_program_call_tests;
#[cfg(test)]
#[doc(hidden)]
pub mod eval_name_scope_tests;
#[cfg(test)]
#[doc(hidden)]
pub mod host_stack_tests;
#[cfg(test)]
#[doc(hidden)]
pub mod string_parts_tests;
#[cfg(test)]
#[doc(hidden)]
pub mod subset_scope_tests;
#[cfg(test)]
#[doc(hidden)]
pub mod subset_tests;
#[cfg(any(test, feature = "test-support"))]
#[doc(hidden)]
pub mod test_host;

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

/// Ordinary builds and producers (with the JIT) support dynamic compilation and execution.
/// Execution-only native support (a static AOT image's, built without the JIT) requires
/// linked code and archived records.
pub const DYNAMIC_EXECUTION_ENABLED: bool = cfg!(feature = "jit");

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
