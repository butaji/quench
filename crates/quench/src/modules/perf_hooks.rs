//! `perf_hooks` (`lib/perf_hooks.js`, `lib/internal/perf/*`): the `performance` object, its
//! Node timing and event loop utilization, `timerify`, and the module's exports.
//!
//! The entry timeline and observers live in `perf_timeline`, histograms in
//! `perf_histogram`; this module assembles them and keeps the group's shared data
//! (`api`): private slot keys, the classes' prototypes and the intrinsics they use. The
//! children hold the helpers, `Performance`, the timing entries and `timerify`.
use super::event_target_shared_vm::missing_args;
use super::node_errors_shared_vm::{ErrorClass, throw_coded};
use crate::modules::js::node_state;
use crate::modules::js::{
    THIRD_ARGUMENT, Context, Outcome, arg, call_method, get, is_nullish, is_undefined, put,
};
use quench_runtime::{DescriptorFields, RootId, RootedError};

#[path = "perf_hooks/helpers.rs"]
mod helpers;
#[path = "perf_hooks/performance.rs"]
mod performance;
#[path = "perf_hooks/timed_functions.rs"]
mod timed_functions;
#[path = "perf_hooks/timing.rs"]
mod timing;

pub(super) use crate::modules::js::define_to_string_tag as define_tag;
pub(crate) use helpers::now;
pub(super) use helpers::{
    api_member, attach_slot, class, define_getter, define_inspect, define_methods, elapsed_ms,
    illegal_constructor, inspect_as, intrinsic, invalid_this, milestone_ms, number_of,
    out_of_range, plain_object, receiver_slot, shared_api, slot, to_text, type_error_arg,
    validate_object,
};
use performance::{brand, create_performance, performance_class, required};
pub(crate) use performance::{
    clear_marks, clear_measures, clear_resource_timings, get_buffer_full_handler, get_entries,
    get_entries_by_name, get_entries_by_type, mark, mark_resource_timing, performance_constructor,
    performance_inspect, performance_now, set_buffer_full_handler, set_resource_timing_buffer_size,
    time_origin, to_json,
};
pub(crate) use timed_functions::{timed_complete, timerified, timerify};
pub(crate) use timing::{
    event_loop_utilization, node_timing_constructor, node_timing_idle_time, node_timing_inspect,
    node_timing_milestone, node_timing_now, node_timing_to_json, node_timing_uv_metrics,
};

pub(super) use crate::modules::util_shared_vm::{validate_function, validate_number};

/// A class member: (name, operation, length).
pub(super) type Method = (&'static str, crate::host::shared_vm::MarkedOperation, f64);
/// A getter: (name, operation).
pub(super) type Getter = (&'static str, crate::host::shared_vm::MarkedOperation);

/// The members of the group's shared data.
pub(super) mod api {
    /// Private keys: a performance entry's fields, a histogram's state, an observer's
    /// callback and observation kind, an entry list's entries, the `performance` brand.
    pub(in crate::modules) const ENTRY_SLOT: &str = "entrySlot";
    pub(in crate::modules) const HISTOGRAM_SLOT: &str = "histogramSlot";
    pub(in crate::modules) const OBSERVER_SLOT: &str = "observerSlot";
    pub(in crate::modules) const LIST_SLOT: &str = "listSlot";
    pub(in crate::modules) const PERFORMANCE_SLOT: &str = "performanceSlot";
    pub(crate) use crate::modules::keys::INSPECT;
    pub(crate) use crate::modules::keys::MAP;
    pub(crate) use crate::modules::keys::MAP_SET;
    pub(in crate::modules) const MAP_CLEAR: &str = "mapClear";
    pub(in crate::modules) const OBJECT_ASSIGN: &str = "objectAssign";
    pub(in crate::modules) const OBJECT_FREEZE: &str = "objectFreeze";
    pub(in crate::modules) const PERFORMANCE: &str = "performance";
    pub(in crate::modules) const ENTRY_PROTOTYPE: &str = "entryPrototype";
    pub(in crate::modules) const NODE_ENTRY_PROTOTYPE: &str = "nodeEntryPrototype";
    pub(in crate::modules) const MARK_PROTOTYPE: &str = "markPrototype";
    pub(in crate::modules) const MEASURE_PROTOTYPE: &str = "measurePrototype";
    pub(in crate::modules) const RESOURCE_PROTOTYPE: &str = "resourcePrototype";
    pub(in crate::modules) const LIST_PROTOTYPE: &str = "listPrototype";
    pub(in crate::modules) const SUPPORTED_ENTRY_TYPES: &str = "supportedEntryTypes";
    pub(in crate::modules) const RECORDABLE_CLASS: &str = "recordableClass";
    pub(in crate::modules) const RECORDABLE_PROTOTYPE: &str = "recordablePrototype";
    pub(in crate::modules) const ELD_PROTOTYPE: &str = "eldPrototype";
}

const PRIVATE_SLOTS: [&str; 5] = [
    api::ENTRY_SLOT,
    api::HISTOGRAM_SLOT,
    api::OBSERVER_SLOT,
    api::LIST_SLOT,
    api::PERFORMANCE_SLOT,
];

/// `Performance.prototype`'s web members, each enumerable, in Node's order.
const PERFORMANCE_METHODS: [Method; 11] = [
    (
        "clearMarks",
        crate::host::shared_vm::marked_operation!("perfClearMarks"),
        0.0,
    ),
    (
        "clearMeasures",
        crate::host::shared_vm::marked_operation!("perfClearMeasures"),
        0.0,
    ),
    (
        "clearResourceTimings",
        crate::host::shared_vm::marked_operation!("perfClearResourceTimings"),
        0.0,
    ),
    (
        "getEntries",
        crate::host::shared_vm::marked_operation!("perfGetEntries"),
        0.0,
    ),
    (
        "getEntriesByName",
        crate::host::shared_vm::marked_operation!("perfGetEntriesByName"),
        1.0,
    ),
    (
        "getEntriesByType",
        crate::host::shared_vm::marked_operation!("perfGetEntriesByType"),
        1.0,
    ),
    (
        "mark",
        crate::host::shared_vm::marked_operation!("perfMark"),
        1.0,
    ),
    (
        "measure",
        crate::host::shared_vm::marked_operation!("perfMeasure"),
        1.0,
    ),
    (
        "now",
        crate::host::shared_vm::marked_operation!("perfNow"),
        0.0,
    ),
    (
        "setResourceTimingBufferSize",
        crate::host::shared_vm::marked_operation!("perfSetResourceTimingBufferSize"),
        1.0,
    ),
    (
        "toJSON",
        crate::host::shared_vm::marked_operation!("perfToJson"),
        0.0,
    ),
];
/// The members before `timeOrigin` in `Performance.prototype`'s key order.
const MEMBERS_BEFORE_TIME_ORIGIN: usize = 10;
/// Node's extensions on `Performance.prototype`, not enumerable.
const PERFORMANCE_EXTENSIONS: [Method; 3] = [
    (
        "eventLoopUtilization",
        crate::host::shared_vm::marked_operation!("perfEventLoopUtilization"),
        2.0,
    ),
    (
        "markResourceTiming",
        crate::host::shared_vm::marked_operation!("perfMarkResourceTiming"),
        7.0,
    ),
    (
        "timerify",
        crate::host::shared_vm::marked_operation!("perfTimerify"),
        1.0,
    ),
];

/// The extensions before `nodeTiming` in `Performance.prototype`'s key order.
const EXTENSIONS_BEFORE_NODE_TIMING: usize = 1;

/// `performance.nodeTiming`'s milestone getters, each named after its milestone; marks may
/// not take these names, and measures read them as the milestones.
pub(super) const NODE_TIMING_MILESTONES: [&str; 6] = [
    "nodeStart",
    "v8Start",
    "environment",
    "loopStart",
    "loopExit",
    "bootstrapComplete",
];
/// `nodeTiming.toJSON()`'s fields after its entry fields, in Node's order.
const NODE_TIMING_JSON: [&str; 7] = [
    "nodeStart",
    "v8Start",
    "bootstrapComplete",
    "environment",
    "loopStart",
    "loopExit",
    "idleTime",
];
const NODE_TIMING_NAME: &str = "node";

/// The nanoseconds of a millisecond, as Node converts clock readings.
pub(super) const NANOS_PER_MILLI: f64 = 1e6;
use quench_runtime::units::{
    MILLISECONDS_PER_SECOND as MILLIS_PER_SECOND, NANOSECONDS_PER_SECOND_F64 as NANOS_PER_SECOND,
};
/// The microseconds of a millisecond, as `timeOrigin` converts the origin timestamp.
const MICROS_PER_MILLI: f64 = 1e3;
/// A milestone not yet reached.
pub(super) const UNREACHED_MILESTONE: f64 = -1.0;

/// `onresourcetimingbufferfull`, the event handler attribute of `BUFFER_FULL_EVENT`, its
/// holder kept with the brand.
const BUFFER_FULL_HANDLER: &str = "onresourcetimingbufferfull";
pub(super) const BUFFER_FULL_EVENT: &str = "resourcetimingbufferfull";

/// A timerified function's data: the function and the histogram.
const TIMERIFIED: [&str; 2] = ["function", "histogram"];
/// A timed call's completion: its function's data, its start and its arguments.
const TIMED_CALL: [&str; 3] = ["timerified", "start", "arguments"];

pub(crate) fn measure(c: &mut Context<'_>, receiver: RootId, args: &[RootId]) -> Outcome {
    brand(c, receiver)?;
    let name = required(c, args, "name")?;
    let start_or_options = arg(c, args, 1);
    let end_mark = arg(c, args, THIRD_ARGUMENT);
    crate::modules::perf_timeline::measure(c, name, start_or_options, end_mark)
}

/// The exports' shared data, retained as the node state's `api`: the private slot keys and
/// the intrinsics the module reads, with the global object they were read from.
fn shared_data(c: &mut Context<'_>) -> Result<(RootId, RootId), RootedError> {
    let api = c.null_object_rooted()?;
    for name in PRIVATE_SLOTS {
        let key = c.private_symbol_rooted(Some(name));
        put(c, api, name, key)?;
    }
    let global = c.global_root()?;
    put_intrinsics(c, api, global)?;
    let retained = c.retain(api)?;
    node_state(c).borrow_mut().native.performance.api = Some(retained);
    Ok((api, global))
}

/// The intrinsics the group's shared data holds, read from the global object.
fn put_intrinsics(c: &mut Context<'_>, api: RootId, global: RootId) -> Result<(), RootedError> {
    let symbol = intrinsic(c, global, "Symbol")?;
    let symbol_for = intrinsic(c, symbol, "for")?;
    let inspect_name = c.string_rooted("nodejs.util.inspect.custom");
    let inspect = c.call_rooted(symbol_for, symbol, &[inspect_name])?;
    put(c, api, api::INSPECT, inspect)?;
    let map = intrinsic(c, global, "Map")?;
    put(c, api, api::MAP, map)?;
    let map_prototype = intrinsic(c, map, "prototype")?;
    for (member, name) in [(api::MAP_SET, "set"), (api::MAP_CLEAR, "clear")] {
        let method = intrinsic(c, map_prototype, name)?;
        put(c, api, member, method)?;
    }
    let object = intrinsic(c, global, "Object")?;
    for (member, name) in [
        (api::OBJECT_ASSIGN, "assign"),
        (api::OBJECT_FREEZE, "freeze"),
    ] {
        let method = intrinsic(c, object, name)?;
        put(c, api, member, method)?;
    }
    Ok(())
}

/// The module's exports, in Node's order.
pub(crate) fn module(c: &mut Context<'_>) -> Outcome {
    // The module keeps its time origin, the process's own.
    crate::host::startup_snapshot::refuse_process_state(c, "performance.timeOrigin")?;
    let (api, global) = shared_data(c)?;
    let binding = super::performance_binding_shared_vm::binding(c)?;
    let constants = get(c, binding, "constants")?;
    let types = super::perf_timeline::build(c)?;
    let performance_class = performance_class(c, global)?;
    let performance = create_performance(c, performance_class)?;
    put(c, api, api::PERFORMANCE, performance)?;
    let (create_histogram, monitor) = super::perf_histogram::build(c)?;

    let module = c.object_rooted()?;
    put(c, module, "Performance", performance_class)?;
    for (name, value) in types {
        put(c, module, name, value)?;
    }
    put(c, module, "monitorEventLoopDelay", monitor)?;
    put(c, module, "createHistogram", create_histogram)?;
    put(c, module, "performance", performance)?;
    c.define_named_data_property_rooted(module, "constants", constants, false, true, false)?;
    Ok(module)
}
