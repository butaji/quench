//! The classes `build` exports: `PerformanceEntry` and its node, mark and measure subclasses,
//! `PerformanceResourceTiming`, `PerformanceObserver` and the observer's entry list.
use super::*;

/// `value` kept in the group's data as `name`.
fn share(c: &mut Context<'_>, name: &str, value: RootId) -> Result<(), RootedError> {
    let shared = crate::modules::perf_hooks::shared_api(c)?;
    put(c, shared, name, value)
}

fn json_method(
    c: &mut Context<'_>,
    prototype: RootId,
    fields: &[&str],
    enumerable: bool,
) -> Result<(), RootedError> {
    let names = fields
        .iter()
        .map(|name| c.string_rooted(name))
        .collect::<Vec<_>>();
    let names = c.array_rooted(&names)?;
    let function = c.host_function_named_with_data(
        crate::host::shared_vm::operation!("perfEntryToJson"),
        "toJSON",
        names,
    )?;
    let zero = c.number(0.0);
    c.define_named_data_property_rooted(function, "length", zero, false, false, true)?;
    c.define_named_data_property_rooted(prototype, "toJSON", function, true, enumerable, true)?;
    Ok(())
}

fn detail_getter(c: &mut Context<'_>, prototype: RootId, class: &str) -> Result<(), RootedError> {
    let class = c.string_rooted(class);
    define_getter(
        c,
        prototype,
        "detail",
        crate::host::shared_vm::marked_operation!("perfEntryDetail"),
        class,
        true,
    )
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
    for (name, op) in ENTRY_GETTERS {
        let undefined = c.undefined();
        define_getter(c, entry_prototype, name, op, undefined, true)?;
    }
    json_method(c, entry_prototype, &ENTRY_JSON, true)?;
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
    json_method(c, prototype, &DETAILED_JSON, false)?;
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
    name: &str,
    slot: &str,
) -> Result<(), RootedError> {
    detail_getter(c, prototype, name)?;
    json_method(c, prototype, &DETAILED_JSON, false)?;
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
    let undefined = c.undefined();
    define_resource_fields(c, prototype, undefined)?;
    define_timing_getters(c, prototype)?;
    define_transfer_and_fields(c, prototype, undefined)?;
    define_tag(c, prototype, "PerformanceResourceTiming")?;
    share(c, api::RESOURCE_PROTOTYPE, prototype)?;
    Ok(resource)
}

/// `name`, `startTime`, `duration` and `initiatorType`: the resource entry's own fields.
fn define_resource_fields(
    c: &mut Context<'_>,
    prototype: RootId,
    undefined: RootId,
) -> Result<(), RootedError> {
    for (name, op) in [
        (
            "name",
            crate::host::shared_vm::marked_operation!("perfResourceName"),
        ),
        (
            "startTime",
            crate::host::shared_vm::marked_operation!("perfResourceStartTime"),
        ),
        (
            "duration",
            crate::host::shared_vm::marked_operation!("perfResourceDuration"),
        ),
    ] {
        define_getter(c, prototype, name, op, undefined, false)?;
    }
    let initiator = c.string_rooted("initiatorType");
    define_getter(
        c,
        prototype,
        "initiatorType",
        crate::host::shared_vm::marked_operation!("perfResourceField"),
        initiator,
        true,
    )
}

/// The timing getters: each reads its path in the entry's timing info.
fn define_timing_getters(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    for (name, path) in RESOURCE_TIMING {
        let path = path
            .iter()
            .map(|step| c.string_rooted(step))
            .collect::<Vec<_>>();
        let path = c.array_rooted(&path)?;
        define_getter(
            c,
            prototype,
            name,
            crate::host::shared_vm::marked_operation!("perfResourceTiming"),
            path,
            true,
        )?;
    }
    Ok(())
}

/// `transferSize`, the `deliveryType` and `responseStatus` fields, and `toJSON`.
fn define_transfer_and_fields(
    c: &mut Context<'_>,
    prototype: RootId,
    undefined: RootId,
) -> Result<(), RootedError> {
    define_getter(
        c,
        prototype,
        "transferSize",
        crate::host::shared_vm::marked_operation!("perfResourceTransferSize"),
        undefined,
        true,
    )?;
    for name in ["deliveryType", "responseStatus"] {
        let field = c.string_rooted(name);
        define_getter(
            c,
            prototype,
            name,
            crate::host::shared_vm::marked_operation!("perfResourceField"),
            field,
            true,
        )?;
    }
    define_methods(
        c,
        prototype,
        &[(
            "toJSON",
            crate::host::shared_vm::marked_operation!("perfResourceToJson"),
            0.0,
        )],
        true,
    )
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
    define_methods(c, observer_prototype, &OBSERVER_METHODS, true)?;
    define_tag(c, observer_prototype, "PerformanceObserver")?;
    define_inspect(
        c,
        observer_prototype,
        crate::host::shared_vm::marked_operation!("perfObserverInspect"),
    )?;
    define_supported_entry_types(c, observer)?;
    Ok(observer)
}

/// The frozen, shared `supportedEntryTypes` list, and the observer's getter for it.
fn define_supported_entry_types(c: &mut Context<'_>, observer: RootId) -> Result<(), RootedError> {
    let types = SUPPORTED_ENTRY_TYPES.map(|name| c.string_rooted(name));
    let types = c.array_rooted(&types)?;
    let freeze = api_member(c, api::OBJECT_FREEZE)?;
    let undefined = c.undefined();
    c.call_rooted(freeze, undefined, &[types])?;
    share(c, api::SUPPORTED_ENTRY_TYPES, types)?;
    define_getter(
        c,
        observer,
        "supportedEntryTypes",
        crate::host::shared_vm::marked_operation!("perfObserverSupportedTypes"),
        undefined,
        false,
    )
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
    define_methods(c, list_prototype, &LIST_METHODS, true)?;
    define_tag(c, list_prototype, "PerformanceObserverEntryList")?;
    define_inspect(
        c,
        list_prototype,
        crate::host::shared_vm::marked_operation!("perfListInspect"),
    )?;
    share(c, api::LIST_PROTOTYPE, list_prototype)?;
    Ok(list)
}
