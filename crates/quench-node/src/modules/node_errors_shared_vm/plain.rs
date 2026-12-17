//! Errors that carry a Node `code` as a plain own property, built or thrown without a prototype.

use super::*;

/// An error of `class` saying `message` whose own enumerable `code` is `code`, the shape
/// `Object.assign(new class(message), { code })` makes; further fields may follow.
pub(crate) fn plain_coded(
    context: &mut NativeContext<'_>,
    class: ErrorClass,
    code: Code,
    message: &str,
) -> Result<RootId, RootedError> {
    plain_text_coded(context, class, code.as_str(), message)
}

/// `plain_coded` for a code that is not a Node `Code`, such as an errno name.
pub(crate) fn plain_text_coded(
    context: &mut NativeContext<'_>,
    class: ErrorClass,
    code: &str,
    message: &str,
) -> Result<RootId, RootedError> {
    let error = class.create(context, message)?;
    let code = context.string_rooted(code);
    define_data(
        context,
        error,
        &[(Key::Name("code"), code)],
        Attrs::ENUMERABLE,
    )?;
    Ok(error)
}

/// `plain_coded`, thrown.
pub(crate) fn throw_plain_coded(
    context: &mut NativeContext<'_>,
    class: ErrorClass,
    code: Code,
    message: &str,
) -> RootedError {
    throw_plain_text_coded(context, class, code.as_str(), message)
}

/// A plain `RangeError` carrying `ERR_OUT_OF_RANGE`, thrown.
pub(crate) fn throw_out_of_range(context: &mut NativeContext<'_>, message: &str) -> RootedError {
    throw_plain_coded(
        context,
        ErrorClass::RangeError,
        crate::modules::codes::OUT_OF_RANGE,
        message,
    )
}

/// `plain_text_coded`, thrown.
pub(crate) fn throw_plain_text_coded(
    context: &mut NativeContext<'_>,
    class: ErrorClass,
    code: &str,
    message: &str,
) -> RootedError {
    plain_text_coded(context, class, code, message)
        .map_or_else(|failure| failure, |error| context.throw(error))
}
