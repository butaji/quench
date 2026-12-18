//! Node's LazyTransform defers stream state until it is observed.
use crate::host::shared_vm::marked_operation;
use crate::host::shared_vm::operation;
use crate::modules::event_target_shared_vm::{
    Accessor, AccessorName, Attrs, Key, Member, MethodData, install_members,
};
use crate::modules::host_members::define_data;
use crate::modules::js::Context;
use quench_runtime::{RootId, RootedError};

pub(crate) fn constructor(c: &mut Context<'_>, transform: RootId) -> Result<RootId, RootedError> {
    let lazy = c.host_constructor_named(operation!("cryptoLazyTransform"), "LazyTransform")?;
    c.set_prototype_rooted(lazy, transform)?;
    let prototype = c.get_named_property_rooted(lazy, quench_runtime::static_name!("prototype"))?;
    let transform_prototype = c.get_named_property_rooted(transform, quench_runtime::static_name!("prototype"))?;
    c.set_prototype_rooted(prototype, transform_prototype)?;
    for name in ["_readableState", "_writableState"] {
        let name = c.string_rooted(name);
        let data = c.record_rooted(false, &["transform", "name"], &[transform, name])?;
        let lazy_state = Member::Accessor(Accessor {
            key: Key::Rooted(name),
            getter: marked_operation!("cryptoLazyStateGet"),
            setter: Some(marked_operation!("cryptoLazyStateSet")),
            getter_data: MethodData::Capture(0),
            setter_data: MethodData::Capture(0),
            naming: AccessorName::Exact(""),
        });
        install_members(c, prototype, &[lazy_state], Attrs::ENUMERABLE, &[data])?;
    }
    Ok(lazy)
}
pub(crate) fn construct(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let options = args.first().copied().unwrap_or_else(|| c.undefined());
    c.assign_named_property_rooted(this, quench_runtime::static_name!("_options"), options)?;
    Ok(c.undefined())
}
pub(crate) fn get(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
    let data = c.host_function_data()?;
    let transform = c.get_named_property_rooted(data, quench_runtime::static_name!("transform"))?;
    let options = c.get_named_property_rooted(this, quench_runtime::static_name!("_options"))?;
    c.call_rooted(transform, this, &[options])?;
    let writable = c.get_named_property_rooted(this, quench_runtime::static_name!("_writableState"))?;
    let no = c.boolean(false);
    c.assign_named_property_rooted(writable, quench_runtime::static_name!("decodeStrings"), no)?;
    let name = c.get_named_property_rooted(data, quench_runtime::static_name!("name"))?;
    c.get_property_rooted(this, name)
}
pub(crate) fn set(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let data = c.host_function_data()?;
    let name = c.get_named_property_rooted(data, quench_runtime::static_name!("name"))?;
    let value = args.first().copied().unwrap_or_else(|| c.undefined());
    define_data(c, this, &[(Key::Rooted(name), value)], Attrs::ENUMERABLE)?;
    Ok(c.undefined())
}
