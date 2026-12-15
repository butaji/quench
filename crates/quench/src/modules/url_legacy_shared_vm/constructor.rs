//! The `Url` class (lib/url.js): made once per realm, with its prototype methods, and the
//! constructor that writes an empty `Url` object.
use super::*;
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};
use crate::modules::js::node_state;

/// The `Url` class, made once.
const URL_CLASS: &str = "\0node/url/Url";
/// `url.parse`'s `length`: `(input, parseQueryString, slashesDenoteHost)`.
const PARSE_LENGTH: f64 = 3.0;

pub(crate) fn class(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    if let Some(class) = node_state(c)
        .borrow()
        .apis
        .builtin_cache
        .get(URL_CLASS)
        .copied()
    {
        return Ok(class);
    }
    let class = c.host_constructor_named(
        crate::host::shared_vm::operation!("urlLegacyConstruct"),
        "Url",
    )?;
    let key = c.string_rooted("length");
    let zero = c.number(0.0);
    install_members(
        c,
        class,
        &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::CONFIGURABLE,
        &[zero],
    )?;
    let prototype = get(c, class, "prototype")?;
    define_prototype_methods(c, prototype)?;
    let class = c.retain(class)?;
    node_state(c)
        .borrow_mut()
        .apis
        .builtin_cache
        .insert(URL_CLASS.to_owned(), class);
    Ok(class)
}

/// The prototype methods of `Url`, each with its `length`.
fn define_prototype_methods(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    for (name, operation_name, length) in [
        (
            "parse",
            crate::host::shared_vm::operation!("urlLegacyParseMethod"),
            PARSE_LENGTH,
        ),
        (
            "format",
            crate::host::shared_vm::operation!("urlLegacyFormatMethod"),
            0.0,
        ),
        (
            "resolve",
            crate::host::shared_vm::operation!("urlLegacyResolveMethod"),
            1.0,
        ),
        (
            "resolveObject",
            crate::host::shared_vm::operation!("urlLegacyResolveObjectMethod"),
            1.0,
        ),
        (
            "parseHost",
            crate::host::shared_vm::operation!("urlLegacyParseHostMethod"),
            0.0,
        ),
    ] {
        let function = c.host_function_named(operation_name, name)?;
        let key = c.string_rooted("length");
        let length = c.number(length);
        install_members(
            c,
            function,
            &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
            Attrs::CONFIGURABLE,
            &[length],
        )?;
        let key = c.string_rooted(name);
        install_members(
            c,
            prototype,
            &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
            Attrs::ENUMERABLE,
            &[function],
        )?;
    }
    Ok(())
}

/// A new `Url` with every field null.
pub(super) fn new_url(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let class = class(c)?;
    c.construct_rooted(class, class, &[])
}

pub(crate) fn construct(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    Legacy::default().write(c, this)?;
    Ok(this)
}

pub(super) fn is_url_instance(c: &mut Context<'_>, value: RootId) -> Result<bool, RootedError> {
    if !c.is_object_rooted(value)? {
        return Ok(false);
    }
    let class = class(c)?;
    c.instance_of_rooted(value, class)
}
