//! Native messaging primitives consumed by Node's `internal/worker` library.

use crate::host::shared_vm::marked_operation;
use crate::host::shared_vm::operation;
use crate::modules::event_target_shared_vm::{Attrs, Key};
use crate::modules::host_members::{define_data, define_value};
use crate::modules::js::{functions, Context};
use quench_runtime::{RootId, RootedError};

crate::modules::js::memo_binding!(Context, "\0binding:messaging", build);

fn build(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    let binding = context.object_rooted()?;
    export_dom_constructors(context, binding)?;
    functions(
        context,
        binding,
        &[
            (
                "structuredClone",
                marked_operation!("messagingStructuredClone"),
            ),
            ("markAsUncloneable", marked_operation!("markAsUncloneable")),
            (
                "markAsUntransferable",
                marked_operation!("markAsUntransferable"),
            ),
            (
                "isMarkedAsUntransferable",
                marked_operation!("isMarkedAsUntransferable"),
            ),
        ],
    )?;
    let setter =
        context.host_function_with_data(operation!("messagingSetDeserializer"), binding)?;
    define_value(
        context,
        binding,
        "setDeserializerCreateObjectFunction",
        setter,
        Attrs::ENUMERABLE,
    )?;
    Ok(binding)
}

/// Node's per-context messaging binding re-exports the DOM exception
/// constructors used by internal consumers such as Web Crypto's
/// getRandomValues() quota check.
fn export_dom_constructors(context: &mut Context<'_>, binding: RootId) -> Result<(), RootedError> {
    let global = context.global_root()?;
    for name in ["DOMException", "QuotaExceededError"] {
        let key = context.string_rooted(name);
        let constructor = context.get_property_rooted(global, key)?;
        define_data(
            context,
            binding,
            &[(Key::Rooted(key), constructor)],
            Attrs::ENUMERABLE,
        )?;
    }
    Ok(())
}

pub(crate) fn set_deserializer(
    context: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let binding = context.host_function_data()?;
    let value = args.first().copied().unwrap_or_else(|| context.undefined());
    context.set_named_property_rooted(binding, "deserializerCreateObjectFunction", value)?;
    Ok(context.undefined())
}
