//! The strict operations the data object carries: assignment and deletion that throw where the
//! ordinary operations refuse.

use crate::modules::js::{Context, THIRD_ARGUMENT, arg};
use quench_runtime::{RootId, RootedError};

/// `(object, key, value) => { 'use strict'; object[key] = value; }`: an assignment that
/// throws where `[[Set]]` refuses it.
pub(crate) fn strict_assign(
    context: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let (object, key, value) = (
        arg(context, args, 0),
        arg(context, args, 1),
        arg(context, args, THIRD_ARGUMENT),
    );
    if !context.set_property_rooted(object, key, value, object)? {
        let name = context.to_string(key)?;
        let error = context.type_error_rooted(&format!(
            "Cannot assign to read only property '{name}' of object"
        ))?;
        return Err(context.throw(error));
    }
    Ok(context.undefined())
}

/// `(object, key) => { 'use strict'; delete object[key]; }`: a deletion that throws where
/// `[[Delete]]` refuses it.
pub(crate) fn strict_delete(
    context: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let (object, key) = (arg(context, args, 0), arg(context, args, 1));
    if !context.delete_property_rooted(object, key)? {
        let name = context.to_string(key)?;
        let error =
            context.type_error_rooted(&format!("Cannot delete property '{name}' of object"))?;
        return Err(context.throw(error));
    }
    Ok(context.undefined())
}
