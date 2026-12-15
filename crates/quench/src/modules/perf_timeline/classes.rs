//! The classes `build` exports: `PerformanceEntry` and its node, mark and measure subclasses,
//! `PerformanceResourceTiming`, `PerformanceObserver` and the observer's entry list.
use super::*;

/// `value` kept in the group's data as `name`.
fn share(c: &mut Context<'_>, name: &str, value: RootId) -> Result<(), RootedError> {
    let shared = crate::modules::perf_hooks::shared_api(c)?;
    put(c, shared, name, value)
}

/// `toJSON`, a method whose data is the array of field names it reports.
const JSON_METHOD: [Member; 1] = [Member::Method(
    Method::named(
        "toJSON",
        crate::host::shared_vm::marked_operation!("perfEntryToJson"),
        MethodData::Capture(0),
    )
    .with_length(0),
)];

/// `toJSON` on `holder`, reporting `fields`, defined with `attrs`.
fn json_method(
    c: &mut Context<'_>,
    holder: RootId,
    fields: &[&str],
    attrs: Attrs,
) -> Result<(), RootedError> {
    let names = fields
        .iter()
        .map(|name| c.string_rooted(name))
        .collect::<Vec<_>>();
    let names = c.array_rooted(&names)?;
    install_members(c, holder, &JSON_METHOD, attrs, &[names])
}

/// The `detail` getter of an entry class, reporting `label` as its data.
fn detail_getter(c: &mut Context<'_>, prototype: RootId, label: &'static str) -> Result<(), RootedError> {
    let members = [getter(
        "detail",
        crate::host::shared_vm::marked_operation!("perfEntryDetail"),
        MethodData::Text(label),
    )];
    install_members(c, prototype, &members, Attrs::ENUMERABLE, &[])
}

/// `PerformanceEntry`: its getters, `toJSON` and inspection, shared as the entry prototype.
pub(super) fn entry_class(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let entry = class(
        c,
        "PerformanceEntry",
        crate::host::shared_vm::marked_operation!("perfEntryConstructor"),
        0.0,
        None,
    )?;
    let entry_prototype = get(c, entry, "prototype")?;
    install_members(c, entry_prototype, &ENTRY_GETTERS, Attrs::ENUMERABLE, &[])?;
    json_method(c, entry_prototype, &ENTRY_JSON, Attrs::ENUMERABLE)?;
    define_inspect(
        c,
        entry_prototype,
        crate::host::shared_vm::marked_operation!("perfEntryInspect"),
    )?;
    share(c, api::ENTRY_PROTOTYPE, entry_prototype)?;
    Ok(entry)
}

/// `PerformanceNodeEntry`: the entries Node's own host code makes, with `detail` and `toJSON`.
pub(super) fn node_entry_class(c: &mut Context<'_>, entry: RootId) -> Result<RootId, RootedError> {
    let node_entry = class(
        c,
        "PerformanceNodeEntry",
        crate::host::shared_vm::marked_operation!("perfEntryConstructor"),
        0.0,
        Some(entry),
    )?;
    let prototype = get(c, node_entry, "prototype")?;
    detail_getter(c, prototype, "NodePerformanceEntry")?;
    json_method(c, prototype, &DETAILED_JSON, Attrs::HIDDEN)?;
    share(c, api::NODE_ENTRY_PROTOTYPE, prototype)?;
    Ok(node_entry)
}

/// `PerformanceMark`: the mark class, with its detail, tag and shared prototype.
pub(super) fn mark_class(c: &mut Context<'_>, entry: RootId) -> Result<RootId, RootedError> {
    let mark = class(
        c,
        "PerformanceMark",
        crate::host::shared_vm::marked_operation!("perfMarkConstructor"),
        1.0,
        Some(entry),
    )?;
    let prototype = get(c, mark, "prototype")?;
    detail_prototype(c, prototype, "PerformanceMark", api::MARK_PROTOTYPE)?;
    Ok(mark)
}

/// `PerformanceMeasure`: the measure class, with its detail, tag and shared prototype.
pub(super) fn measure_class(c: &mut Context<'_>, entry: RootId) -> Result<RootId, RootedError> {
    let measure = class(
        c,
        "PerformanceMeasure",
        crate::host::shared_vm::marked_operation!("perfEntryConstructor"),
        0.0,
        Some(entry),
    )?;
    let prototype = get(c, measure, "prototype")?;
    detail_prototype(c, prototype, "PerformanceMeasure", api::MEASURE_PROTOTYPE)?;
    Ok(measure)
}

/// The `detail` getter, `toJSON` and tag of a detailed entry class, shared under `slot`.
fn detail_prototype(
    c: &mut Context<'_>,
    prototype: RootId,
    name: &'static str,
    slot: &str,
) -> Result<(), RootedError> {
    detail_getter(c, prototype, name)?;
    json_method(c, prototype, &DETAILED_JSON, Attrs::HIDDEN)?;
    define_tag(c, prototype, name)?;
    share(c, slot, prototype)
}

/// `PerformanceResourceTiming`: the entry's own fields, its timing getters and `toJSON`.
pub(super) fn resource_class(c: &mut Context<'_>, entry: RootId) -> Result<RootId, RootedError> {
    let resource = class(
        c,
        "PerformanceResourceTiming",
        crate::host::shared_vm::marked_operation!("perfEntryConstructor"),
        0.0,
        Some(entry),
    )?;
    let prototype = get(c, resource, "prototype")?;
    install_members(c, prototype, &RESOURCE_HIDDEN_FIELDS, Attrs::HIDDEN, &[])?;
    install_members(c, prototype, &RESOURCE_INITIATOR_FIELD, Attrs::ENUMERABLE, &[])?;
    define_timing_getters(c, prototype)?;
    install_members(c, prototype, &RESOURCE_TRANSFER_MEMBERS, Attrs::ENUMERABLE, &[])?;
    define_tag(c, prototype, "PerformanceResourceTiming")?;
    share(c, api::RESOURCE_PROTOTYPE, prototype)?;
    Ok(resource)
}

/// `name`, `startTime` and `duration`: the resource entry's hidden own fields.
const RESOURCE_HIDDEN_FIELDS: [Member; 3] = [
    getter(
        "name",
        crate::host::shared_vm::marked_operation!("perfResourceName"),
        MethodData::Plain,
    ),
    getter(
        "startTime",
        crate::host::shared_vm::marked_operation!("perfResourceStartTime"),
        MethodData::Plain,
    ),
    getter(
        "duration",
        crate::host::shared_vm::marked_operation!("perfResourceDuration"),
        MethodData::Plain,
    ),
];

/// `initiatorType`: an enumerable field reporting its own name.
const RESOURCE_INITIATOR_FIELD: [Member; 1] = [getter(
    "initiatorType",
    crate::host::shared_vm::marked_operation!("perfResourceField"),
    MethodData::Text("initiatorType"),
)];

/// `transferSize`, the `deliveryType` and `responseStatus` fields, and `toJSON`.
const RESOURCE_TRANSFER_MEMBERS: [Member; 4] = [
    getter(
        "transferSize",
        crate::host::shared_vm::marked_operation!("perfResourceTransferSize"),
        MethodData::Plain,
    ),
    getter(
        "deliveryType",
        crate::host::shared_vm::marked_operation!("perfResourceField"),
        MethodData::Text("deliveryType"),
    ),
    getter(
        "responseStatus",
        crate::host::shared_vm::marked_operation!("perfResourceField"),
        MethodData::Text("responseStatus"),
    ),
    method(
        "toJSON",
        crate::host::shared_vm::marked_operation!("perfResourceToJson"),
        0,
    ),
];

/// The timing getters: each reads its path in the entry's timing info, which is its data.
fn define_timing_getters(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    let mut members = Vec::with_capacity(RESOURCE_TIMING.len());
    let mut paths = Vec::with_capacity(RESOURCE_TIMING.len());
    for (index, (name, path)) in RESOURCE_TIMING.into_iter().enumerate() {
        let steps = path
            .iter()
            .map(|step| c.string_rooted(step))
            .collect::<Vec<_>>();
        paths.push(c.array_rooted(&steps)?);
        members.push(getter(
            name,
            crate::host::shared_vm::marked_operation!("perfResourceTiming"),
            MethodData::Capture(index),
        ));
    }
    install_members(c, prototype, &members, Attrs::ENUMERABLE, &paths)
}

/// `PerformanceObserver`: its methods, `supportedEntryTypes` and inspection.
pub(super) fn observer_class(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let observer = class(
        c,
        "PerformanceObserver",
        crate::host::shared_vm::marked_operation!("perfObserverConstructor"),
        1.0,
        None,
    )?;
    let observer_prototype = get(c, observer, "prototype")?;
    install_members(c, observer_prototype, &OBSERVER_METHODS, Attrs::ENUMERABLE, &[])?;
    define_tag(c, observer_prototype, "PerformanceObserver")?;
    define_inspect(
        c,
        observer_prototype,
        crate::host::shared_vm::marked_operation!("perfObserverInspect"),
    )?;
    define_supported_entry_types(c, observer)?;
    Ok(observer)
}

/// `supportedEntryTypes`: a hidden getter on the observer constructor, returning the frozen
/// shared list.
const SUPPORTED_TYPES_GETTER: [Member; 1] = [getter(
    "supportedEntryTypes",
    crate::host::shared_vm::marked_operation!("perfObserverSupportedTypes"),
    MethodData::Plain,
)];

/// The frozen, shared `supportedEntryTypes` list, and the observer's getter for it.
fn define_supported_entry_types(c: &mut Context<'_>, observer: RootId) -> Result<(), RootedError> {
    let types = SUPPORTED_ENTRY_TYPES.map(|name| c.string_rooted(name));
    let types = c.array_rooted(&types)?;
    let freeze = api_member(c, api::OBJECT_FREEZE)?;
    let undefined = c.undefined();
    c.call_rooted(freeze, undefined, &[types])?;
    share(c, api::SUPPORTED_ENTRY_TYPES, types)?;
    install_members(c, observer, &SUPPORTED_TYPES_GETTER, Attrs::HIDDEN, &[])
}

/// `PerformanceObserverEntryList`: the list's methods and inspection, shared as its prototype.
pub(super) fn observer_entry_list_class(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let list = class(
        c,
        "PerformanceObserverEntryList",
        crate::host::shared_vm::marked_operation!("perfEntryConstructor"),
        0.0,
        None,
    )?;
    let list_prototype = get(c, list, "prototype")?;
    install_members(c, list_prototype, &LIST_METHODS, Attrs::ENUMERABLE, &[])?;
    define_tag(c, list_prototype, "PerformanceObserverEntryList")?;
    define_inspect(
        c,
        list_prototype,
        crate::host::shared_vm::marked_operation!("perfListInspect"),
    )?;
    share(c, api::LIST_PROTOTYPE, list_prototype)?;
    Ok(list)
}
