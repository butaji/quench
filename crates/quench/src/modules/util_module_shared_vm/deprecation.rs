//! Deprecation wrappers: `deprecate`, the deprecated exports and one warning per code.

use super::*;
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};

/// `util._extend`'s and `util.log`'s deprecations.
pub(super) const EXTEND_DEPRECATION: (&str, &str) = (
    "DEP0060",
    "The `util._extend` API is deprecated. Please use Object.assign() instead.",
);
pub(super) const LOG_DEPRECATION: (&str, &str) = (
    "DEP0059",
    "The `util.log API is deprecated. Please use console.log() with a custom formatter or a third-party logger instead.",
);

/// `deprecate(fn, message, code)` for a deprecated export of Node's own.
pub(crate) fn deprecated_export(
    c: &mut Context<'_>,
    target: RootId,
    (code, message): (&str, &str),
) -> Result<RootId, RootedError> {
    let message = c.string_rooted(message);
    let code = c.string_rooted(code);
    deprecated_wrapper(c, target, message, code)
}

/// The `code` argument of `util.deprecate(fn, msg, code)`.
const DEPRECATE_CODE_ARG: usize = 2;

/// `util.deprecate(fn, msg, code)`.
pub(crate) fn deprecate(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let target = arg(c, args, 0);
    let message = arg(c, args, 1);
    let code = arg(c, args, DEPRECATE_CODE_ARG);
    if type_of(c, code) != ValueType::Undefined {
        validate_string(c, code, "code")?;
    }
    deprecated_wrapper(c, target, message, code)
}

pub(crate) fn deprecated_wrapper(
    c: &mut Context<'_>,
    target: RootId,
    message: RootId,
    code: RootId,
) -> Result<RootId, RootedError> {
    let state = c.null_object_rooted()?;
    for (name, value) in [("target", target), ("message", message), ("code", code)] {
        let install_key = c.string_rooted(name);
        install_members(
            c,
            state,
            &[Member::Data(
                Key::Rooted(install_key),
                DataValue::Capture(0),
            )],
            Attrs::ENUMERABLE,
            &[value],
        )?;
    }
    let wrapper = c.host_constructor_named_with_data(
        crate::host::shared_vm::operation!("utilDeprecated"),
        "deprecated",
        state,
    )?;
    install_members(
        c,
        state,
        &[Member::Data(Key::Name("wrapper"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[wrapper],
    )?;
    c.set_prototype_rooted(wrapper, target)?;
    let length = get(c, target, "length")?;
    if type_of(c, length) == ValueType::Number {
        let key = c.string_rooted("length");
        install_members(
            c,
            wrapper,
            &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
            Attrs::CONFIGURABLE,
            &[length],
        )?;
    }
    let prototype = get(c, target, "prototype")?;
    let key = c.string_rooted("prototype");
    if c.truthy_rooted(prototype)? {
        c.set_property_rooted(wrapper, key, prototype, wrapper)?;
    } else {
        c.delete_property_rooted(wrapper, key)?;
    }
    Ok(wrapper)
}

/// The deprecated wrapper: warns once, then calls or constructs the original.
pub(crate) fn deprecated(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let state = c.host_function_data()?;
    let process = process(c)?;
    let silenced = get(c, process, "noDeprecation")?;
    if !c.truthy_rooted(silenced)? {
        warn_deprecation(c, state)?;
    }
    let target = get(c, state, "target")?;
    match c.new_target_rooted() {
        Some(new_target) => c.construct_rooted(target, new_target, args),
        None => c.call_rooted(target, this, args),
    }
}

/// `getDeprecationWarningEmitter`: once per wrapper, and once per code across wrappers.
fn warn_deprecation(c: &mut Context<'_>, state: RootId) -> Result<(), RootedError> {
    let warned = get(c, state, "warned")?;
    if c.truthy_rooted(warned)? {
        return Ok(());
    }
    let yes = c.boolean(true);
    install_members(
        c,
        state,
        &[Member::Data(Key::Name("warned"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[yes],
    )?;
    let message = get(c, state, "message")?;
    let code = get(c, state, "code")?;
    let wrapper = get(c, state, "wrapper")?;
    let kind = c.string_rooted("DeprecationWarning");
    let process = process(c)?;
    if type_of(c, code) == ValueType::Undefined {
        let emit = get(c, process, "emitWarning")?;
        c.call_rooted(emit, process, &[message, kind, wrapper])?;
        return Ok(());
    }
    emit_deprecation(c, message, code, wrapper)
}

/// One code history for util wrappers, legacy exports and crypto's implicit-length warning.
pub(crate) fn emit_deprecation(
    c: &mut Context<'_>,
    message: RootId,
    code: RootId,
    wrapper: RootId,
) -> Result<(), RootedError> {
    let codes = inspect::primordial(c, "codesWarned")?;
    let seen = c.get_property_rooted(codes, code)?;
    if c.truthy_rooted(seen)? {
        return Ok(());
    }
    let process = process(c)?;
    let emit = get(c, process, "emitWarning")?;
    let kind = c.string_rooted("DeprecationWarning");
    let yes = c.boolean(true);
    c.call_rooted(emit, process, &[message, kind, code, wrapper])?;
    c.set_property_rooted(codes, code, yes, codes)?;
    Ok(())
}
