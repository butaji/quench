//! Stream construction: the `new` check, `_construct` (which opens the file or adopts the
//! descriptor) and the deprecated `open` the prototype keeps for construction to compare.

use super::is_number;
use super::operations::open;
use crate::modules::js::{Context, Outcome, arg, call_method, captures, closure, get, put};
use crate::modules::stream_shared_vm::{emit, once};
use quench_runtime::{RootId, RootedError};

pub(super) fn needs_new(c: &mut Context<'_>, this: RootId) -> Result<Option<RootId>, RootedError> {
    if c.new_target_rooted().is_some() {
        return Ok(None);
    }
    let [class] = captures(c)?;
    if c.is_object_rooted(this)? && c.instance_of_rooted(this, class)? {
        return Ok(None);
    }
    Ok(Some(class))
}

pub(super) fn stream_class(c: &mut Context<'_>, name: &str) -> Outcome {
    let stream = crate::modules::stream_shared_vm::module(c)?;
    get(c, stream, name)
}

fn construct(c: &mut Context<'_>, this: RootId, args: &[RootId], writing: bool) -> Outcome {
    let callback = arg(c, args, 0);
    let fd = get(c, this, "fd")?;
    if is_number(c, fd) {
        let undefined = c.undefined();
        c.call_rooted(callback, undefined, &[])?;
        return Ok(undefined);
    }
    let open_method = get(c, this, "open")?;
    let prototype_open = default_open(c, writing)?;
    if !c.strict_equal_rooted(open_method, prototype_open)? {
        let opened = closure(
            c,
            crate::host::shared_vm::operation!("fsStreamCustomOpened"),
            "",
            &[callback],
        )?;
        let failed = closure(
            c,
            crate::host::shared_vm::operation!("fsStreamCustomFailed"),
            "",
            &[callback],
        )?;
        once(c, this, "open", opened)?;
        once(c, this, "error", failed)?;
        call_method(c, this, "open", &[])?;
        return Ok(c.undefined());
    }
    let opened = closure(
        c,
        crate::host::shared_vm::operation!("fsStreamOpened"),
        "",
        &[this, callback],
    )?;
    open(c, this, opened)?;
    Ok(c.undefined())
}

pub(crate) fn read_construct(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    construct(c, this, args, false)
}

pub(crate) fn write_construct(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    construct(c, this, args, true)
}

/// The open callback: record the descriptor, finish construction, then `open` and `ready`.
pub(crate) fn opened(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [stream, callback] = captures(c)?;
    let (error, fd) = (arg(c, args, 0), arg(c, args, 1));
    let undefined = c.undefined();
    if c.truthy_rooted(error)? {
        c.call_rooted(callback, undefined, &[error])?;
        return Ok(undefined);
    }
    put(c, stream, "fd", fd)?;
    c.call_rooted(callback, undefined, &[])?;
    let fd = get(c, stream, "fd")?;
    emit(c, stream, "open", &[fd])?;
    emit(c, stream, "ready", &[])?;
    Ok(undefined)
}

pub(crate) fn custom_opened(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [callback] = captures(c)?;
    let undefined = c.undefined();
    c.call_rooted(callback, undefined, &[])
}

pub(crate) fn custom_failed(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [callback] = captures(c)?;
    let error = arg(c, args, 0);
    let undefined = c.undefined();
    c.call_rooted(callback, undefined, &[error])
}

/// The deprecated `open()` the prototype carries, which construction compares against.
fn default_open(c: &mut Context<'_>, writing: bool) -> Outcome {
    let key = if writing {
        "\0fs:openWriteFs"
    } else {
        "\0fs:openReadFs"
    };
    let shared = crate::modules::js::node_state(c);
    let found = shared.borrow().builtin_cache.get(key).copied();
    found.ok_or_else(|| RootedError::host("fs stream classes are not initialized"))
}

/// The deprecated `open()`: does nothing.
pub(crate) fn deprecated_open(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    Ok(c.undefined())
}
