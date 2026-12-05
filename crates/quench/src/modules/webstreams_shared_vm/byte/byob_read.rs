//! The BYOB reader's read: validating the view and the minimum, and the BYOB read's pull-into.

use super::*;

/// `validateBuffer(value, name)`.
pub(super) fn validate_view(
    c: &mut Context<'_>,
    value: RootId,
    name: &str,
) -> Result<super::super::ViewParts, RootedError> {
    match view_parts(c, value)? {
        Some(parts) => Ok(parts),
        None => Err(throw(
            c,
            WebError::ArgType(name, "Buffer, TypedArray, or DataView", value),
        )),
    }
}

// ---- The BYOB reader

/// `ReadableStreamBYOBReader.prototype.read(view, options)`, an async method.
pub(super) fn reader_read(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let promise = deferred(c)?;
    match super::super::attempt(reader_read_steps(c, this, args))? {
        Ok(result) => c.resolve_promise_rooted(promise, result)?,
        Err(failure) => c.reject_promise_rooted(promise, failure)?,
    }
    Ok(promise)
}

fn reader_read_steps(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let reader = this_state(c, this, Brand::ByobReader)?;
    let view = arg(c, args, 0);
    let Some(parts) = view_parts(c, view)? else {
        return Err(throw(
            c,
            WebError::ArgType("view", "Buffer, TypedArray, or DataView", view),
        ));
    };
    let options = dictionary(c, args, 1, "options", Dictionary::ObjectsAndNull)?;
    let buffer_byte_length = buffer_length(c, parts.buffer);
    if parts.length == 0 || buffer_byte_length == 0 {
        return Err(throw(
            c,
            WebError::InvalidState("View or Viewed ArrayBuffer is zero-length or detached"),
        ));
    }
    let minimum = read_minimum(c, view, &parts, options)?;
    let stream = get(c, reader, STREAM)?;
    if is_undefined(c, stream) {
        return Err(throw(
            c,
            WebError::InvalidState("The reader is not attached to a stream"),
        ));
    }
    let promise = deferred(c)?;
    let request = new_request(
        c,
        ReadSteps::Into,
        &[PROMISE, crate::modules::keys::KIND],
        &[promise],
    )?;
    byob_read(c, reader, view, minimum as usize, request)?;
    Ok(promise)
}

/// `options.min` of a BYOB read, defaulting to one, as the number of bytes it must fill.
fn read_minimum(
    c: &mut Context<'_>,
    view: RootId,
    parts: &super::super::ViewParts,
    options: RootId,
) -> Result<f64, RootedError> {
    let min = optional(c, options, "min")?;
    let min = if super::super::is_nullish(c, min) {
        c.number(1.0)
    } else {
        min
    };
    let minimum = read_minimum_number(c, min)?;
    check_minimum_fits(c, view, parts, min, minimum)?;
    Ok(minimum)
}

/// `options.min` as a number: an integer above zero.
fn read_minimum_number(c: &mut Context<'_>, min: RootId) -> Result<f64, RootedError> {
    let Some(minimum) = c.rooted_value(min).and_then(|value| value.as_number()) else {
        return Err(throw(c, WebError::ArgType("options.min", "number", min)));
    };
    if minimum.fract() != 0.0 || !minimum.is_finite() {
        return Err(throw(
            c,
            WebError::ArgValueBecause("options.min", min, "must be an integer"),
        ));
    }
    if minimum <= 0.0 {
        return Err(throw(
            c,
            WebError::ArgValueBecause("options.min", min, "must be greater than 0"),
        ));
    }
    Ok(minimum)
}

/// The minimum may not exceed the view: its byte length for a DataView, its `length` otherwise.
fn check_minimum_fits(
    c: &mut Context<'_>,
    view: RootId,
    parts: &super::super::ViewParts,
    min: RootId,
    minimum: f64,
) -> Done {
    if parts.data_view {
        if minimum > parts.length as f64 {
            return Err(throw(
                c,
                WebError::OutOfRange("options.min", "<= view.byteLength", min),
            ));
        }
        return Ok(());
    }
    let length = get(c, view, "length")?;
    if minimum > c.to_number(length)? {
        return Err(throw(
            c,
            WebError::OutOfRange("options.min", "<= view.length", min),
        ));
    }
    Ok(())
}

/// `readableStreamBYOBReaderRead(reader, view, min, readIntoRequest)`.
pub(super) fn byob_read(
    c: &mut Context<'_>,
    reader: RootId,
    view: RootId,
    minimum: usize,
    request: RootId,
) -> Done {
    let stream = get(c, reader, STREAM)?;
    put_flag(c, stream, super::super::readable::field::DISTURBED, true)?;
    if state(c, stream)? == State::Errored {
        let failure = get(c, stream, super::super::readable::field::STORED_ERROR)?;
        return readable::error_steps(c, request, failure);
    }
    let controller = get(c, stream, CONTROLLER)?;
    pull_into(c, controller, view, minimum, request)
}
