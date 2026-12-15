//! The report document: the report object and its members, the JavaScript stack and heap
//! of the error it describes, and the environment and resource members.
use super::header::{header, Trigger};
use super::resources::{
    cpu_usage, environment, resource_usage, rusage, shared_objects, user_limits,
};
use super::*;
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};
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
    install_members(
        context,
        report,
        &[Member::Data(Key::Name("header"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[header],
    )?;
    let stack = javascript_stack(context, error)?;
    install_members(
        context,
        report,
        &[Member::Data(
            Key::Name("javascriptStack"),
            DataValue::Capture(0),
        )],
        Attrs::ENUMERABLE,
        &[stack],
    )?;
    let heap = javascript_heap(context)?;
    install_members(
        context,
        report,
        &[Member::Data(
            Key::Name("javascriptHeap"),
            DataValue::Capture(0),
        )],
        Attrs::ENUMERABLE,
        &[heap],
    )?;
    let native_stack = context.array_rooted(&[])?;
    install_members(
        context,
        report,
        &[Member::Data(
            Key::Name("nativeStack"),
            DataValue::Capture(0),
        )],
        Attrs::ENUMERABLE,
        &[native_stack],
    )?;
    let usage = resource_usage(context)?;
    install_members(
        context,
        report,
        &[Member::Data(
            Key::Name("resourceUsage"),
            DataValue::Capture(0),
        )],
        Attrs::ENUMERABLE,
        &[usage],
    )?;
    let thread = rusage(crate::modules::process_metrics_shared_vm::thread_rusage())?;
    let thread = cpu_usage(context, &thread)?;
    install_members(
        context,
        report,
        &[Member::Data(
            Key::Name("uvthreadResourceUsage"),
            DataValue::Capture(0),
        )],
        Attrs::ENUMERABLE,
        &[thread],
    )?;
    for name in ["libuv", "workers"] {
        let empty = context.array_rooted(&[])?;
        let install_key = context.string_rooted(name);
        install_members(
            context,
            report,
            &[Member::Data(
                Key::Rooted(install_key),
                DataValue::Capture(0),
            )],
            Attrs::ENUMERABLE,
            &[empty],
        )?;
    }
    if !flag(context, Flag::ExcludeEnv) {
        let environment = environment(context)?;
        install_members(
            context,
            report,
            &[Member::Data(
                Key::Name("environmentVariables"),
                DataValue::Capture(0),
            )],
            Attrs::ENUMERABLE,
            &[environment],
        )?;
    }
    let limits = user_limits(context)?;
    install_members(
        context,
        report,
        &[Member::Data(Key::Name("userLimits"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[limits],
    )?;
    let names: Vec<RootId> = shared_objects()
        .iter()
        .map(|name| context.string_rooted(name))
        .collect();
    let objects = context.array_rooted(&names)?;
    install_members(
        context,
        report,
        &[Member::Data(
            Key::Name("sharedObjects"),
            DataValue::Capture(0),
        )],
        Attrs::ENUMERABLE,
        &[objects],
    )?;
    Ok(report)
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
    install_members(
        context,
        result,
        &[Member::Data(
            Key::Name("errorProperties"),
            DataValue::Capture(0),
        )],
        Attrs::ENUMERABLE,
        &[properties],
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
    match stack {
        None => {
            string(context, result, "message", "No stack.")?;
            let unavailable = context.string_rooted("Unavailable.");
            let lines = context.array_rooted(&[unavailable])?;
            install_members(
                context,
                result,
                &[Member::Data(Key::Name("stack"), DataValue::Capture(0))],
                Attrs::ENUMERABLE,
                &[lines],
            )?;
        }
        Some(stack) => match stack.split_once('\n') {
            None => string(context, result, "message", &stack)?,
            Some((message, rest)) => {
                string(context, result, "message", message)?;
                let mut lines = Vec::new();
                let mut rest = rest;
                while let Some((line, next)) = rest.split_once('\n') {
                    lines.push(context.string_rooted(line.trim_start()));
                    rest = next;
                }
                let lines = context.array_rooted(&lines)?;
                install_members(
                    context,
                    result,
                    &[Member::Data(Key::Name("stack"), DataValue::Capture(0))],
                    Attrs::ENUMERABLE,
                    &[lines],
                )?;
            }
        },
    }
    Ok(())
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
    for (member, statistic) in HEAP_MEMBERS {
        let value = context.get_named_property_rooted(statistics, statistic)?;
        let install_key = context.string_rooted(member);
        install_members(
            context,
            heap,
            &[Member::Data(
                Key::Rooted(install_key),
                DataValue::Capture(0),
            )],
            Attrs::ENUMERABLE,
            &[value],
        )?;
    }
    let spaces = crate::modules::v8_shared_vm::get_heap_space_statistics(context, undefined, &[])?;
    let report_spaces = context.object_rooted()?;
    for space in context.array_like_values_rooted(spaces)? {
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
        let name = context.get_named_property_rooted(space, "space_name")?;
        let name = context.to_string(name)?;
        let install_key = context.string_rooted(&name);
        install_members(
            context,
            report_spaces,
            &[Member::Data(
                Key::Rooted(install_key),
                DataValue::Capture(0),
            )],
            Attrs::ENUMERABLE,
            &[record],
        )?;
    }
    install_members(
        context,
        heap,
        &[Member::Data(Key::Name("heapSpaces"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[report_spaces],
    )?;
    Ok(heap)
}
