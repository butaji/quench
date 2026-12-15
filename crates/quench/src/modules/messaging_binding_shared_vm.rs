//! Native messaging primitives consumed by Node's `internal/worker` library.

use crate::modules::host_members::define_data;
use crate::modules::event_target_shared_vm::{Attrs, Key};
use crate::host::shared_vm::marked_operation;
use crate::modules::js::{functions, Context};
use quench_runtime::{RootId, RootedError};

pub(crate) fn binding(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    crate::host::shared_vm::commonjs::cached_native_binding(context, "\0binding:messaging", build)
}

fn build(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    let binding = context.object_rooted()?;
    // Node's per-context messaging binding re-exports the DOM exception
    // constructors used by internal consumers such as Web Crypto's
    // getRandomValues() quota check.
    let global = context.global_root()?;
    for name in ["DOMException", "QuotaExceededError"] {
        let key = context.string_rooted(name);
        let constructor = context.get_property_rooted(global, key)?;
        define_data(context, binding, &[(Key::Rooted(key), constructor)], Attrs::ENUMERABLE)?;
    }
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
    let setter = context.host_function_with_data(
        crate::host::shared_vm::operation!("messagingSetDeserializer"),
        binding,
    )?;
    let key = context.string_rooted("setDeserializerCreateObjectFunction");
    define_data(context, binding, &[(Key::Rooted(key), setter)], Attrs::ENUMERABLE)?;
    Ok(binding)
}

pub(crate) fn set_deserializer(
    context: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let binding = context.host_function_data()?;
    let key = context.string_rooted("deserializerCreateObjectFunction");
    let value = args.first().copied().unwrap_or_else(|| context.undefined());
    context.set_property_rooted(binding, key, value, binding)?;
    Ok(context.undefined())
}
