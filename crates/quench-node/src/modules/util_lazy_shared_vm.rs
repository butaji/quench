//! Node's lazy data properties: a property that reads a library module's export on first
//! access (SetLazyDataProperty), and the lazy data globals of the host table.
use crate::host::shared_vm::{operation, GlobalDefinition, HOST_GLOBALS};
use crate::modules::event_target_shared_vm::{Attrs, Key};
use crate::modules::host_members::define_data;
use crate::modules::js::get;
use quench_runtime::{HostClosure, NativeContext, RootId, RootedError};

fn lazy_initializer() -> HostClosure<5> {
    HostClosure::new(operation!("utilLazyPropertyInitialize"))
}

/// Node's native SetLazyDataProperty protocol, using Core's genuine lazy data slots.
pub(crate) fn define_lazy_properties(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let [target, id, keys, options @ ..] = args else {
        return Err(RootedError::host(
            "defineLazyProperties requires target, id and keys",
        ));
    };
    let length = get(context, *keys, "length")?;
    let length = context.to_number(length)? as usize;
    let enumerable = match options.first() {
        Some(value) => context.truthy_rooted(*value)?,
        None => true,
    };
    // Each key reads the same-named export.
    for index in 0..length {
        let key = get(context, *keys, &index.to_string())?;
        define_lazy_export(context, *target, *id, key, key, enumerable)?;
    }
    Ok(context.undefined())
}

/// `property` on `target` reads export `export` of library module `id` on first access.
fn define_lazy_export(
    context: &mut NativeContext<'_>,
    target: RootId,
    id: RootId,
    property: RootId,
    export: RootId,
    enumerable: bool,
) -> Result<(), RootedError> {
    let name = context.to_string(property)?;
    let flag = context.boolean(enumerable);
    let initializer = lazy_initializer().bind(context, [target, id, property, flag, export])?;
    context.define_lazy_data_properties_rooted(target, &[&name], enumerable, initializer)
}

/// Defines the lazy data globals of the host table on the global object.
pub(crate) fn install_lazy_globals(context: &mut NativeContext<'_>) -> Result<(), RootedError> {
    let global = context.global_root()?;
    for row in HOST_GLOBALS {
        if let GlobalDefinition::LazyData { module, export } = row.definition {
            let property = context.string_rooted(row.name);
            let id = context.string_rooted(module);
            let export = if export == row.name {
                property
            } else {
                context.string_rooted(export)
            };
            define_lazy_export(context, global, id, property, export, row.enumerable)?;
        }
    }
    Ok(())
}

pub(crate) fn initialize_lazy_export(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let [target, id, key, flag, export] = lazy_initializer().captures(context)?;
    let export = if context
        .rooted_value(export)
        .is_some_and(|value| value.is_undefined())
    {
        key
    } else {
        export
    };
    let enumerable = context.truthy_rooted(flag)?;
    let id = context.to_string(id)?;
    let module = crate::host::shared_vm::commonjs::builtin_require(context, &id)?;
    let value = context.get_property_rooted(module, export)?;
    let attrs = if enumerable {
        Attrs::ENUMERABLE
    } else {
        Attrs::HIDDEN
    };
    define_data(context, target, &[(Key::Rooted(key), value)], attrs)?;
    Ok(context.undefined())
}
