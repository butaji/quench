//! Node's `AbortError`: the message, the own-property layout and the `cause` it carries.

use super::*;

/// The message of an `AbortError` with no text of its own.
pub(crate) const ABORTED: &str = "The operation was aborted";

/// The own-property order of an `AbortError`.
#[derive(Clone, Copy)]
pub(crate) enum AbortLayout {
    /// `code`, `name`, then `cause`.
    CodeName,
    /// `name`, `code`, then `cause`.
    NameCode,
    /// `cause`, `code`, `name`.
    CauseFirst,
}

/// The `cause` an `AbortError` is given, and how it is installed.
#[derive(Clone, Copy)]
pub(crate) enum Cause {
    /// This value, non-enumerable.
    Value(RootId),
    /// `signal.reason`, non-enumerable.
    Reason(RootId),
    /// `signal.reason`, enumerable, and left out when it is `undefined`.
    EnumerableReason(RootId),
}

/// Node's `AbortError`: `message`, `code` `ABORT_ERR` and `name` `AbortError`, in `layout`'s order,
/// with `cause` when given and `prototype` in place of `Error.prototype` when given.
pub(crate) fn abort_error(
    context: &mut NativeContext<'_>,
    message: &str,
    layout: AbortLayout,
    cause: Option<Cause>,
    prototype: Option<RootId>,
) -> Result<RootId, RootedError> {
    let error = context.error_rooted(message)?;
    if let Some(prototype) = prototype {
        context.set_prototype_rooted(error, prototype)?;
    }
    let cause = match cause {
        None => None,
        Some(Cause::Value(value)) => Some((value, Attrs::HIDDEN)),
        Some(Cause::Reason(signal)) => Some((get(context, signal, "reason")?, Attrs::HIDDEN)),
        Some(Cause::EnumerableReason(signal)) => {
            let reason = get(context, signal, "reason")?;
            (!is_undefined(context, reason)).then_some((reason, Attrs::ENUMERABLE))
        }
    };
    let code = context.string_rooted("ABORT_ERR");
    let name = context.string_rooted("AbortError");
    let (first, second) = match layout {
        AbortLayout::NameCode => ((Key::Name("name"), name), (Key::Name("code"), code)),
        AbortLayout::CodeName | AbortLayout::CauseFirst => {
            ((Key::Name("code"), code), (Key::Name("name"), name))
        }
    };
    let cause_first = matches!(layout, AbortLayout::CauseFirst);
    if cause_first {
        define_cause(context, error, cause)?;
    }
    define_data(context, error, &[first, second], Attrs::ENUMERABLE)?;
    if !cause_first {
        define_cause(context, error, cause)?;
    }
    Ok(error)
}

/// Installs `cause`, if any, as `cause` with its attributes.
fn define_cause(
    context: &mut NativeContext<'_>,
    error: RootId,
    cause: Option<(RootId, Attrs)>,
) -> Result<(), RootedError> {
    match cause {
        Some((value, attrs)) => define_data(context, error, &[(Key::Name("cause"), value)], attrs),
        None => Ok(()),
    }
}
