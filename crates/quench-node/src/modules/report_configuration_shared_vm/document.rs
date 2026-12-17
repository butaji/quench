//! The report document: the report object and its members, the JavaScript stack and heap
//! of the error it describes, and the environment and resource members.
use super::header::{header, Trigger};
use super::resources::{
    cpu_usage, environment, resource_usage, rusage, shared_objects, user_limits,
};
use super::*;
use crate::modules::event_target_shared_vm::{Attrs, Key};
use crate::modules::host_members::{define_data, define_value};
use crate::modules::js::Context;
use quench_runtime::{RootId, RootedError};

/// Report heap members and the `getHeapStatistics()` members they report.
const HEAP_MEMBERS: [(&str, &str); 14] = [
    ("totalMemory", "total_heap_size"),
    ("executableMemory", "total_heap_size_executable"),
    ("totalCommittedMemory", "total_physical_size"),
    ("availableMemory", "total_available_size"),
    ("totalGlobalHandlesMemory", "total_global_handles_size"),
    ("usedGlobalHandlesMemory", "used_global_handles_size"),
    ("usedMemory", "used_heap_size"),
    ("memoryLimit", "heap_size_limit"),
    ("mallocedMemory", "malloced_memory"),
    ("externalMemory", "external_memory"),
    ("peakMallocedMemory", "peak_malloced_memory"),
    ("nativeContextCount", "number_of_native_contexts"),
    ("detachedContextCount", "number_of_detached_contexts"),
    ("doesZapGarbage", "does_zap_garbage"),
];

/// The report document, as plain objects.
pub(super) fn document(
    context: &mut Context<'_>,
    event: &str,
    trigger: Trigger,
    filename: Option<&str>,
    error: Option<RootId>,
) -> Result<RootId, RootedError> {
    let report = context.object_rooted()?;
    let header = header(context, event, trigger, filename)?;
    define_data(
        context,
        report,
        &[(Key::Name("header"), header)],
        Attrs::ENUMERABLE,
    )?;
    define_stack_members(context, report, error)?;
    define_resource_members(context, report)?;
    define_environment_members(context, report)?;
    Ok(report)
}

/// The stack members: the JavaScript stack of the error, the JavaScript heap, and the empty native stack.
fn define_stack_members(
    context: &mut Context<'_>,
    report: RootId,
    error: Option<RootId>,
) -> Result<(), RootedError> {
    let stack = javascript_stack(context, error)?;
    define_data(
        context,
        report,
        &[(Key::Name("javascriptStack"), stack)],
        Attrs::ENUMERABLE,
    )?;
    let heap = javascript_heap(context)?;
    define_data(
        context,
        report,
        &[(Key::Name("javascriptHeap"), heap)],
        Attrs::ENUMERABLE,
    )?;
    let native_stack = context.array_rooted(&[])?;
    define_data(
        context,
        report,
        &[(Key::Name("nativeStack"), native_stack)],
        Attrs::ENUMERABLE,
    )
}

/// The resource members: the process's resource usage, the thread's CPU usage, and the empty
/// `libuv` and `workers` lists.
fn define_resource_members(context: &mut Context<'_>, report: RootId) -> Result<(), RootedError> {
    let usage = resource_usage(context)?;
    define_data(
        context,
        report,
        &[(Key::Name("resourceUsage"), usage)],
        Attrs::ENUMERABLE,
    )?;
    let thread = rusage(crate::modules::process_metrics_shared_vm::thread_rusage())?;
    let thread = cpu_usage(context, &thread)?;
    define_data(
        context,
        report,
        &[(Key::Name("uvthreadResourceUsage"), thread)],
        Attrs::ENUMERABLE,
    )?;
    for name in ["libuv", "workers"] {
        let empty = context.array_rooted(&[])?;
        define_value(context, report, name, empty, Attrs::ENUMERABLE)?;
    }
    Ok(())
}

/// The environment, user limits and shared objects members.
fn define_environment_members(
    context: &mut Context<'_>,
    report: RootId,
) -> Result<(), RootedError> {
    if !flag(context, Flag::ExcludeEnv) {
        let environment = environment(context)?;
        define_data(
            context,
            report,
            &[(Key::Name("environmentVariables"), environment)],
            Attrs::ENUMERABLE,
        )?;
    }
    let limits = user_limits(context)?;
    define_data(
        context,
        report,
        &[(Key::Name("userLimits"), limits)],
        Attrs::ENUMERABLE,
    )?;
    let names: Vec<RootId> = shared_objects()
        .iter()
        .map(|name| context.string_rooted(name))
        .collect();
    let objects = context.array_rooted(&names)?;
    define_data(
        context,
        report,
        &[(Key::Name("sharedObjects"), objects)],
        Attrs::ENUMERABLE,
    )
}

/// The report's description of `error`'s stack: its first line, the following lines but
/// the last, and its other enumerable own properties as strings.
fn javascript_stack(
    context: &mut Context<'_>,
    error: Option<RootId>,
) -> Result<RootId, RootedError> {
    let result = context.object_rooted()?;
    let stack = match error {
        Some(error) => context.get_named_property_rooted(error, "stack")?,
        None => context.undefined(),
    };
    let stack = context
        .string_text(stack)?
        .filter(|stack| !stack.is_empty());
    stack_members(context, result, stack)?;
    let properties = error_properties(context, error)?;
    define_data(
        context,
        result,
        &[(Key::Name("errorProperties"), properties)],
        Attrs::ENUMERABLE,
    )?;
    Ok(result)
}

/// The `message` and `stack` members: a missing stack reads as unavailable, and the lines
/// of a stack after its message's first line are its frames but the last.
fn stack_members(
    context: &mut Context<'_>,
    result: RootId,
    stack: Option<String>,
) -> Result<(), RootedError> {
    let Some(stack) = stack else {
        string(context, result, "message", "No stack.")?;
        let unavailable = context.string_rooted("Unavailable.");
        return define_stack(context, result, &[unavailable]);
    };
    let Some((message, rest)) = stack.split_once('\n') else {
        return string(context, result, "message", &stack);
    };
    string(context, result, "message", message)?;
    let frames = stack_frames(context, rest);
    define_stack(context, result, &frames)
}

/// Defines the `stack` member as the array of `lines`.
fn define_stack(
    context: &mut Context<'_>,
    result: RootId,
    lines: &[RootId],
) -> Result<(), RootedError> {
    let lines = context.array_rooted(lines)?;
    define_data(
        context,
        result,
        &[(Key::Name("stack"), lines)],
        Attrs::ENUMERABLE,
    )
}

/// The frame strings of a stack, every line after the first but the last.
fn stack_frames(context: &mut Context<'_>, mut rest: &str) -> Vec<RootId> {
    let mut lines = Vec::new();
    while let Some((line, next)) = rest.split_once('\n') {
        lines.push(context.string_rooted(line.trim_start()));
        rest = next;
    }
    lines
}

/// The error's own enumerable properties other than `stack` and `message`, as strings.
fn error_properties(
    context: &mut Context<'_>,
    error: Option<RootId>,
) -> Result<RootId, RootedError> {
    let properties = context.object_rooted()?;
    if let Some(error) = error {
        for key in context.enumerable_own_keys_rooted(error, false, true)? {
            let name = context.to_string(key)?;
            if matches!(name.as_str(), "stack" | "message") {
                continue;
            }
            let value = context.get_property_rooted(error, key)?;
            let value = context.to_string(value)?;
            string(context, properties, &name, &value)?;
        }
    }
    Ok(properties)
}

fn javascript_heap(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    let undefined = context.undefined();
    let statistics = crate::modules::v8_shared_vm::get_heap_statistics(context, undefined, &[])?;
    let heap = context.object_rooted()?;
    define_heap_statistics(context, heap, statistics)?;
    let spaces = crate::modules::v8_shared_vm::get_heap_space_statistics(context, undefined, &[])?;
    let report_spaces = heap_spaces(context, spaces)?;
    define_data(
        context,
        heap,
        &[(Key::Name("heapSpaces"), report_spaces)],
        Attrs::ENUMERABLE,
    )?;
    Ok(heap)
}

/// Defines each of `HEAP_MEMBERS` on `heap`, read from the heap `statistics`.
fn define_heap_statistics(
    context: &mut Context<'_>,
    heap: RootId,
    statistics: RootId,
) -> Result<(), RootedError> {
    for (member, statistic) in HEAP_MEMBERS {
        let value = context.get_named_property_rooted(statistics, statistic)?;
        define_value(context, heap, member, value, Attrs::ENUMERABLE)?;
    }
    Ok(())
}

/// The report's heap spaces, by space name, from the per-space `spaces` statistics.
fn heap_spaces(context: &mut Context<'_>, spaces: RootId) -> Result<RootId, RootedError> {
    let report_spaces = context.object_rooted()?;
    for space in context.array_like_values_rooted(spaces)? {
        let record = heap_space_record(context, space)?;
        let name = context.get_named_property_rooted(space, "space_name")?;
        let name = context.to_string(name)?;
        define_value(context, report_spaces, &name, record, Attrs::ENUMERABLE)?;
    }
    Ok(report_spaces)
}

/// One heap space's report: its size, committed memory, capacity, used and available bytes.
fn heap_space_record(context: &mut Context<'_>, space: RootId) -> Result<RootId, RootedError> {
    let read = |context: &mut Context<'_>, name: &str| -> Result<f64, RootedError> {
        let value = context.get_named_property_rooted(space, name)?;
        context.to_number(value)
    };
    let [size, used, available, physical] = [
        "space_size",
        "space_used_size",
        "space_available_size",
        "physical_space_size",
    ]
    .map(|name| read(context, name));
    let (used, available) = (used?, available?);
    let record = context.object_rooted()?;
    for (name, value) in [
        ("memorySize", size?),
        ("committedMemory", physical?),
        ("capacity", used + available),
        ("used", used),
        ("available", available),
    ] {
        number(context, record, name, value)?;
    }
    Ok(record)
}
