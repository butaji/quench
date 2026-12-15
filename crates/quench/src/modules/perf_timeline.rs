//! The performance timeline (`lib/internal/perf/{performance_entry,usertiming,
//! resource_timing,observe}.js`): entries, the buffers `performance` keeps, the mark
//! timings measures read, and the observers entries are delivered to.
//!
//! An entry's fields are one record in a private slot (`ENTRY_FIELDS`); the buffers,
//! mark timings and connected observers are host state (`Timeline`), each entry retained
//! while a buffer holds it.
use super::event_target_shared_vm::missing_args;
use super::node_errors_shared_vm::{throw_coded, ErrorClass};
use super::perf_hooks::{
    api, api_member, attach_slot, class, define_inspect, define_tag, getter, illegal_constructor,
    inspect_as, method, milestone_ms, number_of, plain_object, receiver_slot, slot, to_text,
    type_error_arg, validate_function, validate_number,
};
use crate::modules::event_target_shared_vm::{Attrs, Member, Method, MethodData, install_members};
use crate::modules::js::{arg, call_method, get, is_nullish, is_undefined, put, Context, Outcome};
use crate::modules::util_shared_vm::validate_object;
use quench_runtime::{RootId, RootedError, Runtime};
use std::collections::HashMap;

mod buffers;
mod classes;
mod delivery;
mod entries;
mod lists;
mod observers;
mod resources;
mod user_timing;

pub(crate) use buffers::buffered_entries;
pub(super) use buffers::clear_buffer;
pub(crate) use delivery::{dispatch_observers, enqueue, observe_node_entry};
pub(crate) use entries::{
    entry_constructor, entry_detail, entry_duration, entry_inspect, entry_name, entry_start_time,
    entry_to_json, entry_type, node_entry,
};
pub(crate) use lists::{
    list_get_entries, list_get_entries_by_name, list_get_entries_by_type, list_inspect,
};
pub(crate) use observers::{
    observer_constructor, observer_disconnect, observer_inspect, observer_observe,
    observer_supported_types, observer_take_records,
};
pub(super) use resources::{mark_resource_timing, set_resource_limit};
pub(crate) use resources::{
    resource_buffer_full, resource_duration, resource_field, resource_name, resource_start_time,
    resource_timing, resource_to_json, resource_transfer_size,
};
pub(crate) use user_timing::mark_constructor;
pub(super) use user_timing::{clear_mark_timings, mark, measure};

/// The timeline's host state.
pub(crate) struct Timeline {
    marks: Vec<RootId>,
    measures: Vec<RootId>,
    resources: Vec<RootId>,
    /// Resource entries past the limit, offered back after a `resourcetimingbufferfull`.
    overflow: Vec<RootId>,
    overflow_pending: bool,
    resource_limit: usize,
    /// The latest start time of each mark name, which measures read.
    mark_times: HashMap<String, f64>,
    observers: Vec<Observer>,
    /// The observers with entries to deliver, in the order they first had one.
    pending: Vec<RootId>,
    dispatch_queued: bool,
    /// The buffer types already warned of growing past `BUFFER_WARN_SIZE`.
    warned: Vec<String>,
}

/// `kPerformanceEntryBufferWarnSize` and Node's default resource timing buffer size.
const BUFFER_WARN_SIZE: usize = 1_000_000;
const DEFAULT_RESOURCE_LIMIT: usize = 250;

impl Default for Timeline {
    fn default() -> Self {
        Self {
            marks: Vec::new(),
            measures: Vec::new(),
            resources: Vec::new(),
            overflow: Vec::new(),
            overflow_pending: false,
            resource_limit: DEFAULT_RESOURCE_LIMIT,
            mark_times: HashMap::new(),
            observers: Vec::new(),
            pending: Vec::new(),
            dispatch_queued: false,
            warned: Vec::new(),
        }
    }
}

/// A connected observer: the types it observes and the entries it has yet to deliver.
pub(crate) struct Observer {
    object: RootId,
    types: Vec<String>,
    buffer: Vec<RootId>,
}

/// The buffers `performance` keeps, by entry type.
#[derive(Clone, Copy)]
pub(crate) enum Buffer {
    Mark,
    Measure,
    Resource,
}

/// Each buffer's entry type and the method that clears it, in [`Buffer`] order.
const BUFFERS: [(&str, &str); Buffer::ALL.len()] = [
    ("mark", "performance.clearMarks"),
    ("measure", "performance.clearMeasures"),
    ("resource", "performance.clearResourceTimings"),
];

impl Buffer {
    const ALL: [Self; 3] = [Self::Mark, Self::Measure, Self::Resource];

    fn entry_type(self) -> &'static str {
        BUFFERS[self as usize].0
    }

    fn of(entry_type: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|buffer| buffer.entry_type() == entry_type)
    }

    fn entries(self, timeline: &mut Timeline) -> &mut Vec<RootId> {
        match self {
            Self::Mark => &mut timeline.marks,
            Self::Measure => &mut timeline.measures,
            Self::Resource => &mut timeline.resources,
        }
    }

    /// The method that clears it, which the buffer warning names.
    fn clearer(self) -> &'static str {
        BUFFERS[self as usize].1
    }
}

/// `PerformanceObserver.supportedEntryTypes`.
const SUPPORTED_ENTRY_TYPES: [&str; 9] = [
    "dns", "function", "gc", "http", "http2", "mark", "measure", "net", "resource",
];
use super::perf_hooks::NODE_TIMING_MILESTONES as READ_ONLY_MARKS;

/// An entry's fields, in a record; a resource entry adds its timing.
const ENTRY_FIELDS: [&str; 5] = ["name", "entryType", "startTime", "duration", "detail"];
const RESOURCE_FIELDS: [&str; 10] = [
    "name",
    "entryType",
    "startTime",
    "duration",
    "detail",
    "timingInfo",
    "initiatorType",
    "cacheMode",
    "deliveryType",
    "responseStatus",
];
/// The fields each entry class's `toJSON` reports.
const ENTRY_JSON: [&str; 4] = ["name", "entryType", "startTime", "duration"];
const DETAILED_JSON: [&str; 5] = ["name", "entryType", "startTime", "duration", "detail"];

/// An observer's slot: its callback and observation kind.
const OBSERVER_FIELDS: [&str; 2] = ["callback", "kind"];
/// `kTypeSingle` and `kTypeMultiple`.
const OBSERVE_SINGLE: f64 = 0.0;
const OBSERVE_MULTIPLE: f64 = 1.0;

/// `PerformanceEntry.prototype`'s getters, each enumerable and reading its own field.
const ENTRY_GETTERS: [Member; 4] = [
    getter(
        "name",
        crate::host::shared_vm::marked_operation!("perfEntryName"),
        MethodData::Plain,
    ),
    getter(
        "entryType",
        crate::host::shared_vm::marked_operation!("perfEntryType"),
        MethodData::Plain,
    ),
    getter(
        "startTime",
        crate::host::shared_vm::marked_operation!("perfEntryStartTime"),
        MethodData::Plain,
    ),
    getter(
        "duration",
        crate::host::shared_vm::marked_operation!("perfEntryDuration"),
        MethodData::Plain,
    ),
];
/// `PerformanceResourceTiming.prototype`'s timing getters: (name, path in its timing info).
const RESOURCE_TIMING: [(&str, &[&str]); 15] = [
    ("workerStart", &["finalServiceWorkerStartTime"]),
    ("redirectStart", &["redirectStartTime"]),
    ("redirectEnd", &["redirectEndTime"]),
    ("fetchStart", &["postRedirectStartTime"]),
    (
        "domainLookupStart",
        &["finalConnectionTimingInfo", "domainLookupStartTime"],
    ),
    (
        "domainLookupEnd",
        &["finalConnectionTimingInfo", "domainLookupEndTime"],
    ),
    (
        "connectStart",
        &["finalConnectionTimingInfo", "connectionStartTime"],
    ),
    (
        "connectEnd",
        &["finalConnectionTimingInfo", "connectionEndTime"],
    ),
    (
        "secureConnectionStart",
        &["finalConnectionTimingInfo", "secureConnectionStartTime"],
    ),
    (
        "nextHopProtocol",
        &["finalConnectionTimingInfo", "ALPNNegotiatedProtocol"],
    ),
    ("requestStart", &["finalNetworkRequestStartTime"]),
    ("responseStart", &["finalNetworkResponseStartTime"]),
    ("responseEnd", &["endTime"]),
    ("encodedBodySize", &["encodedBodySize"]),
    ("decodedBodySize", &["decodedBodySize"]),
];
/// `PerformanceResourceTiming.prototype.toJSON`'s fields.
const RESOURCE_JSON: [&str; 23] = [
    "name",
    "entryType",
    "startTime",
    "duration",
    "initiatorType",
    "nextHopProtocol",
    "workerStart",
    "redirectStart",
    "redirectEnd",
    "fetchStart",
    "domainLookupStart",
    "domainLookupEnd",
    "connectStart",
    "connectEnd",
    "secureConnectionStart",
    "requestStart",
    "responseStart",
    "responseEnd",
    "transferSize",
    "encodedBodySize",
    "decodedBodySize",
    "deliveryType",
    "responseStatus",
];
/// `transferSize`: the header overhead Node adds to the encoded body, by cache mode.
const TRANSFER_OVERHEAD: f64 = 300.0;
const CACHE_LOCAL: &str = "local";
const CACHE_VALIDATED: &str = "validated";

/// `PerformanceObserver.prototype`'s methods, each enumerable.
const OBSERVER_METHODS: [Member; 3] = [
    method(
        "observe",
        crate::host::shared_vm::marked_operation!("perfObserverObserve"),
        0,
    ),
    method(
        "disconnect",
        crate::host::shared_vm::marked_operation!("perfObserverDisconnect"),
        0,
    ),
    method(
        "takeRecords",
        crate::host::shared_vm::marked_operation!("perfObserverTakeRecords"),
        0,
    ),
];
/// `PerformanceObserverEntryList.prototype`'s methods, each enumerable.
const LIST_METHODS: [Member; 3] = [
    method(
        "getEntries",
        crate::host::shared_vm::marked_operation!("perfListGetEntries"),
        0,
    ),
    method(
        "getEntriesByType",
        crate::host::shared_vm::marked_operation!("perfListGetEntriesByType"),
        1,
    ),
    method(
        "getEntriesByName",
        crate::host::shared_vm::marked_operation!("perfListGetEntriesByName"),
        1,
    ),
];

fn timeline<T>(c: &mut Context<'_>, f: impl FnOnce(&mut Timeline) -> T) -> T {
    let shared = crate::modules::js::node_state(c);
    let mut state = shared.borrow_mut();
    f(&mut state.native.performance.timeline)
}

/// The entry classes, in the module's export order.
pub(super) fn build(c: &mut Context<'_>) -> Result<Vec<(&'static str, RootId)>, RootedError> {
    let entry = classes::entry_class(c)?;
    classes::node_entry_class(c, entry)?;
    let mark = classes::mark_class(c, entry)?;
    let measure = classes::measure_class(c, entry)?;
    let resource = classes::resource_class(c, entry)?;
    let observer = classes::observer_class(c)?;
    let list = classes::observer_entry_list_class(c)?;
    Ok(vec![
        ("PerformanceEntry", entry),
        ("PerformanceMark", mark),
        ("PerformanceMeasure", measure),
        ("PerformanceObserver", observer),
        ("PerformanceObserverEntryList", list),
        ("PerformanceResourceTiming", resource),
    ])
}

/// Releases the timeline's roots with the heap that held them.
pub(crate) fn release(runtime: &mut Runtime<crate::host::NodeHost>, timeline: Timeline) {
    let Timeline {
        marks,
        measures,
        resources,
        overflow,
        observers,
        ..
    } = timeline;
    let observed = observers
        .into_iter()
        .flat_map(|observer| observer.buffer.into_iter().chain([observer.object]));
    for root in marks
        .into_iter()
        .chain(measures)
        .chain(resources)
        .chain(overflow)
        .chain(observed)
    {
        runtime.release_root(root);
    }
}

quench_runtime::snap_struct!(Observer {
    object,
    types,
    buffer
});
quench_runtime::snap_struct!(Timeline {
    marks,
    measures,
    resources,
    overflow,
    overflow_pending,
    resource_limit,
    mark_times,
    observers,
    pending,
    dispatch_queued,
    warned,
});
