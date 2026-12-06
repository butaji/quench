//! `new Blob(sources, options)`: the sources' parts, the options and the Blob's record.

use super::*;

/// `new Blob(sources, options)` on `this`.
pub(super) fn construct_blob(
    c: &mut Context<'_>,
    this: RootId,
    sources: RootId,
    options: RootId,
) -> Result<RootId, RootedError> {
    let sources = iterable_sources(c, sources)?;
    validate_dictionary(c, options, "options")?;
    let (kind, endings) = blob_options(c, options)?;
    let (total, parts) = read_sources(c, sources, endings == NATIVE)?;
    let handle = binding::create_handle(c, &parts)?;
    let kind = normalize_type(c, kind)?;
    let state = blob_record(c, handle, total, kind)?;
    crate::modules::private_slots::write(c, this, SLOT, state)?;
    Ok(state)
}

/// The `sources` argument, defaulted to no parts and required to be a sequence.
fn iterable_sources(c: &mut Context<'_>, sources: RootId) -> Result<RootId, RootedError> {
    let sources = if is_undefined(c, sources) {
        c.array_rooted(&[])?
    } else {
        sources
    };
    if !is_sequence(c, sources)? {
        let error = crate::modules::util_shared_vm::argument_type_error_with_expected(
            c,
            sources,
            "sources",
            "a sequence",
        )?;
        return Err(error);
    }
    Ok(sources)
}

/// Whether `value` is an iterable object that is not a string.
fn is_sequence(c: &mut Context<'_>, value: RootId) -> Result<bool, RootedError> {
    let is_string = matches!(
        c.value_type_rooted(value),
        Some(quench_runtime::ValueType::String)
    );
    Ok(!is_nullish(c, value) && !is_string && {
        let global = c.global_root()?;
        let symbol = get(c, global, "Symbol")?;
        let iterator = get(c, symbol, "iterator")?;
        let method = c.get_property_rooted(value, iterator)?;
        c.is_callable_rooted(method)?
    })
}

/// The `type` and the checked `endings` of a Blob's options, with the defaults applied.
fn blob_options(c: &mut Context<'_>, options: RootId) -> Result<(RootId, String), RootedError> {
    let (kind, endings) = if is_nullish(c, options) {
        (c.string_rooted(""), c.string_rooted(TRANSPARENT))
    } else {
        let kind = get(c, options, TYPE)?;
        let endings = get(c, options, "endings")?;
        (
            if is_undefined(c, kind) {
                c.string_rooted("")
            } else {
                kind
            },
            if is_undefined(c, endings) {
                c.string_rooted(TRANSPARENT)
            } else {
                endings
            },
        )
    };
    let endings_text = c.to_string(endings)?;
    if endings_text != TRANSPARENT && endings_text != NATIVE {
        let endings = c.string_rooted(&endings_text);
        return Err(throw(c, WebError::ArgValue("options.endings", endings)));
    }
    Ok((kind, endings_text))
}

/// The total length and the handle parts of each source, in order.
fn read_sources(
    c: &mut Context<'_>,
    sources: RootId,
    native: bool,
) -> Result<(f64, Vec<RootId>), RootedError> {
    let mut total = 0.0;
    let mut parts = Vec::new();
    let iterator = c.iterator_rooted(sources)?;
    while let Some(item) = c.iterator_step_rooted(&iterator)? {
        let (length, part) = source(c, item, native)?;
        total += length;
        parts.push(part);
    }
    Ok((total, parts))
}

/// Node's `validateDictionary`: `null`, `undefined`, objects and functions.
fn validate_dictionary(c: &mut Context<'_>, value: RootId, name: &str) -> Result<(), RootedError> {
    if is_nullish(c, value) || c.is_object_rooted(value)? || c.is_callable_rooted(value)? {
        return Ok(());
    }
    Err(
        crate::modules::util_shared_vm::argument_type_error_with_expected(
            c,
            value,
            name,
            "a dictionary",
        )?,
    )
}
