//! `node:v8` (lib/v8.js and its bindings src/node_v8.cc, src/heap_utils.cc,
//! src/node_serdes.cc). Heap statistics report Quench's heap: one space, sized by the
//! runtime's heap accounting, under Node's default heap limit. A heap snapshot is V8's
//! format holding only its root; the GC profiler and coverage report nothing collected.
use crate::modules::js::{arg, call_method, get, is_undefined, methods, node_state, put, Context};
use quench_runtime::{RootId, RootedError};

#[path = "v8_shared_vm/heap.rs"]
mod heap;
#[path = "v8_shared_vm/profiling.rs"]
mod profiling;
#[path = "v8_shared_vm/promises.rs"]
mod promises;
#[path = "v8_shared_vm/query.rs"]
mod query;
#[path = "v8_shared_vm/serialization.rs"]
mod serialization;
#[path = "v8_shared_vm/snapshot.rs"]
mod snapshot;

pub(crate) use heap::{
    get_cpp_heap_statistics, get_heap_code_statistics, get_heap_space_statistics,
    get_heap_statistics,
};
pub(crate) use profiling::{gc_profiler, gc_profiler_start, gc_profiler_stop};
use promises::promise_hooks;
pub(crate) use promises::{
    add_promise_hook, create_promise_hook, emit_promise_hooks, stop_all_promise_hooks,
    stop_promise_hook,
};
pub(crate) use query::{query_objects, query_objects_public};
use serialization::classes;
pub(crate) use serialization::{
    default_deserializer, default_serializer, deserialize, read_host_object, read_raw_bytes,
    serialize, write_host_object,
};
pub(crate) use snapshot::{
    get_heap_snapshot, is_building_snapshot, not_building_snapshot, write_heap_snapshot,
};

fn put_number(
    c: &mut Context<'_>,
    object: RootId,
    name: &str,
    value: f64,
) -> Result<(), RootedError> {
    let value = c.number(value);
    put(c, object, name, value)
}

fn validate_object(c: &mut Context<'_>, value: RootId, name: &str) -> Result<(), RootedError> {
    let object = c.value_type_rooted(value) == Some(quench_runtime::ValueType::Object)
        && !c.is_array_rooted(value)?;
    if !object {
        return Err(super::util_shared_vm::argument_type_error(
            c, value, name, "Object",
        )?);
    }
    Ok(())
}

fn validate_boolean_option(
    c: &mut Context<'_>,
    options: RootId,
    name: &str,
) -> Result<(), RootedError> {
    let value = get(c, options, name)?;
    if !is_undefined(c, value)
        && c.rooted_value(value)
            .and_then(|value| value.as_bool())
            .is_none()
    {
        return Err(super::util_shared_vm::argument_type_error(
            c,
            value,
            &format!("options.{name}"),
            "boolean",
        )?);
    }
    Ok(())
}

/// `emitExperimentalWarning(feature)`: once per environment, which marks the feature in
/// its builtin cache.
pub(crate) fn warn_experimental_once(
    c: &mut Context<'_>,
    feature: &'static str,
    message: &str,
) -> Result<(), RootedError> {
    let mut first = false;
    crate::host::shared_vm::commonjs::cached_native_binding(c, feature, |c| {
        first = true;
        Ok(c.undefined())
    })?;
    if !first {
        return Ok(());
    }
    let process = node_state(c)
        .borrow()
        .process
        .module
        .ok_or_else(|| RootedError::host("process is not initialized"))?;
    let message = c.string_rooted(message);
    let kind = c.string_rooted("ExperimentalWarning");
    call_method(c, process, "emitWarning", &[message, kind])?;
    Ok(())
}

/// `setFlagsFromString(flags)`: Quench has no V8 flags to set.
pub(crate) fn set_flags_from_string(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let flags = arg(c, args, 0);
    if c.string_text(flags)?.is_none() {
        return Err(super::util_shared_vm::argument_type_error(
            c, flags, "flags", "string",
        )?);
    }
    Ok(c.undefined())
}

/// `setHeapSnapshotNearHeapLimit(limit)`: Quench writes no snapshot near its limit.
pub(crate) fn set_heap_snapshot_near_heap_limit(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let limit = arg(c, args, 0);
    let maximum = c.number(f64::from(u32::MAX));
    super::util_shared_vm::validate_integer(c, limit, "limit", 1.0, maximum)?;
    Ok(c.undefined())
}

/// `takeCoverage()` and `stopCoverage()`: Quench writes no V8 coverage.
pub(crate) fn coverage(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    Ok(c.undefined())
}

fn object_with_methods(
    c: &mut Context<'_>,
    methods: &[(&str, crate::host::shared_vm::MarkedOperation)],
) -> Result<RootId, RootedError> {
    let object = c.object_rooted()?;
    for (name, operation) in methods {
        let function = c.host_function_named(operation.id(), name)?;
        put(c, object, name, function)?;
    }
    Ok(object)
}

/// `node:v8`'s exports, in Node's order.
pub(crate) fn module(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let module = c.object_rooted()?;
    let classes = classes(c)?;
    export_heap_functions(c, module)?;
    for name in [
        "Serializer",
        "Deserializer",
        "DefaultSerializer",
        "DefaultDeserializer",
    ] {
        let class = get(c, classes, name)?;
        put(c, module, name, class)?;
    }
    export_serialization_functions(c, module)?;
    let hooks = promise_hooks(c)?;
    put(c, module, "promiseHooks", hooks)?;
    export_function(
        c,
        module,
        "queryObjects",
        crate::host::shared_vm::marked_operation!("v8QueryObjectsPublic"),
    )?;
    export_startup_snapshot(c, module)?;
    export_function(
        c,
        module,
        "setHeapSnapshotNearHeapLimit",
        crate::host::shared_vm::marked_operation!("v8SetHeapSnapshotNearHeapLimit"),
    )?;
    export_gc_profiler(c, module)?;
    export_function(
        c,
        module,
        "isStringOneByteRepresentation",
        crate::host::shared_vm::marked_operation!("v8IsStringOneByteRepresentation"),
    )?;
    Ok(module)
}

/// Defines `module[name]` as the host function of `operation`.
fn export_function(
    c: &mut Context<'_>,
    module: RootId,
    name: &str,
    operation: crate::host::shared_vm::MarkedOperation,
) -> Result<(), RootedError> {
    let function = c.host_function_named(operation.id(), name)?;
    put(c, module, name, function)
}

/// The heap and cache exports, which are functions of this module.
fn export_heap_functions(c: &mut Context<'_>, module: RootId) -> Result<(), RootedError> {
    for (name, operation) in [
        (
            "cachedDataVersionTag",
            crate::host::shared_vm::marked_operation!("v8CachedDataVersionTag"),
        ),
        (
            "getHeapSnapshot",
            crate::host::shared_vm::marked_operation!("v8GetHeapSnapshot"),
        ),
        (
            "getHeapStatistics",
            crate::host::shared_vm::marked_operation!("v8GetHeapStatistics"),
        ),
        (
            "getHeapSpaceStatistics",
            crate::host::shared_vm::marked_operation!("v8GetHeapSpaceStatistics"),
        ),
        (
            "getHeapCodeStatistics",
            crate::host::shared_vm::marked_operation!("v8GetHeapCodeStatistics"),
        ),
        (
            "getCppHeapStatistics",
            crate::host::shared_vm::marked_operation!("v8GetCppHeapStatistics"),
        ),
        (
            "setFlagsFromString",
            crate::host::shared_vm::marked_operation!("v8SetFlagsFromString"),
        ),
    ] {
        export_function(c, module, name, operation)?;
    }
    Ok(())
}

/// The serialization and coverage exports, which are functions of this module.
fn export_serialization_functions(c: &mut Context<'_>, module: RootId) -> Result<(), RootedError> {
    for (name, operation) in [
        (
            "deserialize",
            crate::host::shared_vm::marked_operation!("v8Deserialize"),
        ),
        (
            "takeCoverage",
            crate::host::shared_vm::marked_operation!("v8Coverage"),
        ),
        (
            "stopCoverage",
            crate::host::shared_vm::marked_operation!("v8Coverage"),
        ),
        (
            "serialize",
            crate::host::shared_vm::marked_operation!("v8Serialize"),
        ),
        (
            "writeHeapSnapshot",
            crate::host::shared_vm::marked_operation!("v8WriteHeapSnapshot"),
        ),
    ] {
        export_function(c, module, name, operation)?;
    }
    Ok(())
}

/// `startupSnapshot`: its methods are only callable while building a snapshot.
fn export_startup_snapshot(c: &mut Context<'_>, module: RootId) -> Result<(), RootedError> {
    let snapshot = object_with_methods(
        c,
        &[
            (
                "addDeserializeCallback",
                crate::host::shared_vm::marked_operation!("v8NotBuildingSnapshot"),
            ),
            (
                "addSerializeCallback",
                crate::host::shared_vm::marked_operation!("v8NotBuildingSnapshot"),
            ),
            (
                "setDeserializeMainFunction",
                crate::host::shared_vm::marked_operation!("v8NotBuildingSnapshot"),
            ),
            (
                "isBuildingSnapshot",
                crate::host::shared_vm::marked_operation!("v8IsBuildingSnapshot"),
            ),
        ],
    )?;
    put(c, module, "startupSnapshot", snapshot)
}

/// `GCProfiler`, whose prototype holds `start` and `stop`.
fn export_gc_profiler(c: &mut Context<'_>, module: RootId) -> Result<(), RootedError> {
    let profiler = c.host_constructor_named(
        crate::host::shared_vm::operation!("v8GcProfiler"),
        "GCProfiler",
    )?;
    let prototype = get(c, profiler, "prototype")?;
    let start = crate::host::shared_vm::operation!("v8GcProfilerStart");
    methods(
        c,
        prototype,
        &[
            ("start", start),
            (
                "stop",
                crate::host::shared_vm::operation!("v8GcProfilerStop"),
            ),
        ],
    )?;
    put(c, module, "GCProfiler", profiler)
}

/// `internalBinding('v8')`: the members Node's library reads that Quench keeps.
pub(crate) fn binding(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    crate::host::shared_vm::commonjs::cached_native_binding(c, "\0binding:v8", |c| {
        object_with_methods(
            c,
            &[
                (
                    "cachedDataVersionTag",
                    crate::host::shared_vm::marked_operation!("v8CachedDataVersionTag"),
                ),
                (
                    "setFlagsFromString",
                    crate::host::shared_vm::marked_operation!("v8SetFlagsFromString"),
                ),
                (
                    "setHeapSnapshotNearHeapLimit",
                    crate::host::shared_vm::marked_operation!("v8SetHeapSnapshotNearHeapLimit"),
                ),
                (
                    "isStringOneByteRepresentation",
                    crate::host::shared_vm::marked_operation!("v8IsStringOneByteRepresentation"),
                ),
            ],
        )
    })
}

/// `internalBinding('heap_utils')`.
pub(crate) fn heap_utils_binding(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    crate::host::shared_vm::commonjs::cached_native_binding(c, "\0binding:heap_utils", |c| {
        object_with_methods(
            c,
            &[
                (
                    "triggerHeapSnapshot",
                    crate::host::shared_vm::marked_operation!("v8WriteHeapSnapshot"),
                ),
                (
                    "createHeapSnapshotStream",
                    crate::host::shared_vm::marked_operation!("v8GetHeapSnapshot"),
                ),
            ],
        )
    })
}

/// `internalBinding('internal_only_v8')`.
pub(crate) fn internal_only_binding(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    crate::host::shared_vm::commonjs::cached_native_binding(c, "\0binding:internal_only_v8", |c| {
        object_with_methods(
            c,
            &[(
                "queryObjects",
                crate::host::shared_vm::marked_operation!("v8QueryObjects"),
            )],
        )
    })
}

/// `ScriptCompiler::CachedDataVersionTag()`: Quench's code cache format is its own, so the
/// tag names this engine build rather than V8's.
pub(crate) fn cached_data_tag() -> u32 {
    const FNV_OFFSET: u32 = 0x811c_9dc5;
    const FNV_PRIME: u32 = 0x0100_0193;
    let identity = concat!("quench-", env!("CARGO_PKG_VERSION"));
    identity.bytes().fold(FNV_OFFSET, |hash, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(FNV_PRIME)
    })
}

pub(crate) fn cached_data_version_tag(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    Ok(c.number(f64::from(cached_data_tag())))
}

pub(crate) fn is_string_one_byte_representation(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let value = match args.first() {
        Some(value) => c.string_code_units(*value)?,
        None => None,
    };
    let one_byte = value.is_some_and(|units| units.iter().all(|unit| *unit <= u16::from(u8::MAX)));
    Ok(c.boolean(one_byte))
}
