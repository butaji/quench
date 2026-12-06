//! Old-style streams: `Readable.prototype.wrap` adopts an EventEmitter source, and
//! `Readable.wrap` builds a readable over one.

use super::*;

/// `Readable.prototype.wrap(stream)`: adopt an old-style stream as this readable's source.
pub(crate) fn wrap(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let source = arg(c, args, 0);
    let paused = c.boolean(false);
    let record = c.null_object_rooted()?;
    put(c, record, "readable", this)?;
    put(c, record, "source", source)?;
    put(c, record, "paused", paused)?;
    listen_to_source(c, source, record)?;
    let read = closure(
        c,
        crate::host::shared_vm::operation!("streamWrapRead"),
        "",
        &[record],
    )?;
    put(c, this, "_read", read)?;
    adopt_source_methods(c, this, source)?;
    Ok(this)
}

/// Subscribes the wrap's record listeners to the source's `data`, `end`, `error`, `close`
/// and `destroy` events.
fn listen_to_source(
    c: &mut Context<'_>,
    source: RootId,
    record: RootId,
) -> Result<(), RootedError> {
    for (event, operation) in [
        (
            "data",
            crate::host::shared_vm::operation!("streamWrapOnData"),
        ),
        ("end", crate::host::shared_vm::operation!("streamWrapOnEnd")),
        (
            "error",
            crate::host::shared_vm::operation!("streamWrapOnError"),
        ),
        (
            "close",
            crate::host::shared_vm::operation!("streamWrapOnClose"),
        ),
        (
            "destroy",
            crate::host::shared_vm::operation!("streamWrapOnClose"),
        ),
    ] {
        let listener = closure(c, operation, "", &[record])?;
        on(c, source, event, listener)?;
    }
    Ok(())
}

/// Binds each function of the source the wrapper does not own to the source.
fn adopt_source_methods(
    c: &mut Context<'_>,
    this: RootId,
    source: RootId,
) -> Result<(), RootedError> {
    let global = c.global_root()?;
    let object = get(c, global, "Object")?;
    let keys = call_method(c, object, "keys", &[source])?;
    for key in c.array_like_values_rooted(keys)?.into_iter().skip(1) {
        let own = c.get_property_rooted(this, key)?;
        let member = c.get_property_rooted(source, key)?;
        if is_undefined(c, own) && c.is_callable_rooted(member)? {
            let bound = call_method(c, member, "bind", &[source])?;
            c.set_property_rooted(this, key, bound, this)?;
        }
    }
    Ok(())
}

pub(crate) fn wrap_on_data(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [record] = captures(c)?;
    let chunk = arg(c, args, 0);
    let readable = get(c, record, "readable")?;
    let source = get(c, record, "source")?;
    let pushed = call_method(c, readable, "push", &[chunk])?;
    let pause = get(c, source, "pause")?;
    if !c.truthy_rooted(pushed)? && c.truthy_rooted(pause)? {
        put_bool(c, record, "paused", true)?;
        c.call_rooted(pause, source, &[])?;
    }
    Ok(c.undefined())
}

pub(crate) fn wrap_on_end(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [record] = captures(c)?;
    let readable = get(c, record, "readable")?;
    let null = c.null();
    call_method(c, readable, "push", &[null])?;
    Ok(c.undefined())
}

pub(crate) fn wrap_on_error(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [record] = captures(c)?;
    let error = arg(c, args, 0);
    let readable = get(c, record, "readable")?;
    error_or_destroy(c, readable, error, false)?;
    Ok(c.undefined())
}

pub(crate) fn wrap_on_close(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [record] = captures(c)?;
    let readable = get(c, record, "readable")?;
    call_method(c, readable, "destroy", &[])?;
    Ok(c.undefined())
}

pub(crate) fn wrap_read(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [record] = captures(c)?;
    let source = get(c, record, "source")?;
    let paused = get(c, record, "paused")?;
    let resume = get(c, source, "resume")?;
    if c.truthy_rooted(paused)? && c.truthy_rooted(resume)? {
        put_bool(c, record, "paused", false)?;
        c.call_rooted(resume, source, &[])?;
    }
    Ok(c.undefined())
}

/// `Readable.wrap(src, options)`: a readable over an old-style stream, destroying it along.
pub(crate) fn wrap_static(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let (source, options) = (arg(c, args, 0), arg(c, args, 1));
    let settings = c.object_rooted()?;
    let mut object_mode = get(c, source, "readableObjectMode")?;
    if is_nullish(c, object_mode) {
        object_mode = get(c, source, "objectMode")?;
    }
    if is_nullish(c, object_mode) {
        object_mode = c.boolean(true);
    }
    put(c, settings, "objectMode", object_mode)?;
    if !is_nullish(c, options) {
        let global = c.global_root()?;
        let object = get(c, global, "Object")?;
        call_method(c, object, "assign", &[settings, options])?;
    }
    let destroy = closure(
        c,
        crate::host::shared_vm::operation!("streamWrapDestroy"),
        "destroy",
        &[source],
    )?;
    put(c, settings, "destroy", destroy)?;
    let readable = intrinsic(c, |i| i.class(Class::Readable))?;
    let wrapper = c.construct_rooted(readable, readable, &[settings])?;
    call_method(c, wrapper, "wrap", &[source])
}

/// The `destroy` a `Readable.wrap` wrapper takes: destroy the source, then call back.
pub(crate) fn wrap_destroy(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [source] = captures(c)?;
    let (error, callback) = (arg(c, args, 0), arg(c, args, 1));
    destroy::destroyer(c, source, error)?;
    let undefined = c.undefined();
    c.call_rooted(callback, undefined, &[error])?;
    Ok(undefined)
}
