//! The `ERR_OUT_OF_RANGE` RangeError the validators throw.
use super::{decorate_range_error, hide_range_error};
use quench_runtime::{NativeContext, RootId, RootedError};

/// Node's `ERR_OUT_OF_RANGE` RangeError with `message`, decorated and hidden the way the
/// validators present it; the caller throws it.
pub(in crate::modules) fn out_of_range_error(
    context: &mut NativeContext<'_>,
    message: &str,
) -> Result<RootId, RootedError> {
    let error = context.range_error_rooted(message)?;
    decorate_range_error(context, error, crate::modules::codes::OUT_OF_RANGE)?;
    hide_range_error(context, error, crate::modules::codes::OUT_OF_RANGE)?;
    Ok(error)
}
