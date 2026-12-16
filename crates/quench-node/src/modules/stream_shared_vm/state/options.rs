//! The constructor options a state reads: `options?.[name]`, the encoding and the disabled
//! `emitClose`/`autoDestroy` flags, and the `StringDecoder` a stream's encoding builds.

use super::*;

/// `options?.[name]`.
pub(crate) fn option(c: &mut Context<'_>, options: RootId, name: &str) -> Outcome {
    if is_nullish(c, options) {
        return Ok(c.undefined());
    }
    get(c, options, name)
}

/// The encoding a state's `defaultEncoding` option names: `None` for UTF-8 (its own bit).
pub(super) fn default_encoding(
    c: &mut Context<'_>,
    options: RootId,
) -> Result<Option<RootId>, RootedError> {
    let value = option(c, options, "defaultEncoding")?;
    if is_nullish(c, value) {
        return Ok(None);
    }
    let name = c.string_text(value)?;
    if name
        .as_deref()
        .is_some_and(|name| name == "utf8" || name == "utf-8")
    {
        return Ok(None);
    }
    if name.as_deref().is_some_and(is_encoding) {
        return Ok(Some(value));
    }
    let shown = c.to_string(value)?;
    Err(errors::throw(c, StreamError::UnknownEncoding(shown)))
}

/// `Buffer.isEncoding(name)`.
pub(crate) fn is_encoding(name: &str) -> bool {
    !name.is_empty() && crate::modules::buffer_codec::canonical_encoding(name).is_some()
}

/// The `emitClose: false` and `autoDestroy: false` options.
pub(super) fn clear_disabled(
    c: &mut Context<'_>,
    state: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    for (name, bit) in [("emitClose", EMIT_CLOSE), ("autoDestroy", AUTO_DESTROY)] {
        let value = option(c, options, name)?;
        let no = c.boolean(false);
        if c.strict_equal_rooted(value, no)? {
            change(c, state, 0, bit)?;
        }
    }
    Ok(())
}

/// `new StringDecoder(encoding)`.
pub(crate) fn string_decoder(c: &mut Context<'_>, encoding: RootId) -> Outcome {
    let module = crate::host::shared_vm::commonjs::builtin!(c, "string_decoder")?;
    let constructor = get(c, module, "StringDecoder")?;
    c.construct_rooted(constructor, constructor, &[encoding])
}
