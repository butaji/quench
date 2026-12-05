//! The hot object's property names, and the property operations the HMR code shares.

use crate::modules::js::Context;
use quench_runtime::{RootId, RootedError};

// The hot object's registrations, as non-enumerable properties the guest cannot name.
pub(super) const SELF_ACCEPTED: &str = "\0quench:hmr:selfAccepted";
pub(super) const DECLINED: &str = "\0quench:hmr:declined";
pub(super) const INVALIDATED: &str = "\0quench:hmr:invalidated";
pub(super) const ACCEPT_CALLBACKS: &str = "\0quench:hmr:acceptCallbacks";
pub(super) const DEPENDENCY_ACCEPTS: &str = "\0quench:hmr:dependencyAccepts";
pub(super) const DISPOSE_CALLBACKS: &str = "\0quench:hmr:disposeCallbacks";
pub(super) const REGISTRATION_DEPENDENCIES: &str = "dependencies";
pub(super) const REGISTRATION_CALLBACK: &str = "callback";
pub(super) const REGISTRATION_EXPECTS_ARRAY: &str = "expectsArray";

pub(super) fn flag(
    context: &mut Context<'_>,
    hot: RootId,
    name: &str,
) -> Result<bool, RootedError> {
    let value = context.get_named_property_rooted(hot, name)?;
    context.truthy_rooted(value)
}

pub(super) fn append(
    context: &mut Context<'_>,
    object: RootId,
    property: &str,
    value: RootId,
) -> Result<(), RootedError> {
    let current = context.get_named_property_rooted(object, property)?;
    let mut values = context.array_like_values_rooted(current)?;
    values.push(value);
    let replacement = context.array_rooted(&values)?;
    set(context, object, property, replacement, false)
}

pub(super) fn set(
    context: &mut Context<'_>,
    object: RootId,
    property: &str,
    value: RootId,
    enumerable: bool,
) -> Result<(), RootedError> {
    let key = context.string_rooted(property);
    context
        .define_data_property_rooted(object, key, value, true, enumerable, true)
        .map(|_| ())
}

pub(super) fn set_bool(
    context: &mut Context<'_>,
    object: RootId,
    property: &str,
    value: bool,
    enumerable: bool,
) -> Result<(), RootedError> {
    let value = context.boolean(value);
    set(context, object, property, value, enumerable)
}

pub(super) fn throw_type_error(
    context: &mut Context<'_>,
    message: &str,
) -> Result<RootedError, RootedError> {
    let error = context.type_error_rooted(message)?;
    Ok(context.throw(error))
}

pub(super) fn release(context: &mut Context<'_>, root: Option<RootId>) {
    if let Some(root) = root {
        context.release_root(root);
    }
}
