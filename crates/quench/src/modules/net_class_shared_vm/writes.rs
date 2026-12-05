//! The Socket's write, end and destroy members, which forward to the transport operations.

use super::timers::socket_reset_timeout;
use super::*;

/// `_writev`: writes complete in order, so the last chunk's completion is the flush barrier
/// and an earlier failure is reported through it.
pub(crate) fn socket_write_chunks(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (chunks, callback) = (arg(c, args, 0), arg(c, args, 1));
    let entries = c.array_like_values_rooted(chunks)?;
    let undefined = c.undefined();
    let barrier = c.array_rooted(&[callback, undefined])?;
    let count = entries.len();
    for (index, entry) in entries.into_iter().enumerate() {
        let chunk = get(c, entry, "chunk")?;
        let last = c.boolean(index + 1 == count);
        let data = c.array_rooted(&[barrier, last])?;
        let completion = c.host_function_named_with_data(
            crate::host::shared_vm::operation!("netSocketWritevPart"),
            "",
            data,
        )?;
        let failed = crate::modules::stream_shared_vm::attempt(invoke(
            c,
            "write",
            &[this, chunk, completion],
        ))?;
        if let Err(error) = failed {
            let failure = get(c, barrier, "1")?;
            let reported = if is_undefined(c, failure) {
                error
            } else {
                failure
            };
            c.call_rooted(callback, undefined, &[reported])?;
            return Ok(undefined);
        }
    }
    Ok(undefined)
}

pub(crate) fn socket_writev_part(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let data = c.host_function_data()?;
    let barrier = get(c, data, "0")?;
    let last = truthy(c, data, "1")?;
    let error = arg(c, args, 0);
    let failure = get(c, barrier, "1")?;
    if !last {
        if is_undefined(c, failure) && c.truthy_rooted(error)? {
            set(c, barrier, "1", error)?;
        }
        return Ok(c.undefined());
    }
    let callback = get(c, barrier, "0")?;
    let reported = if is_undefined(c, failure) {
        error
    } else {
        failure
    };
    let undefined = c.undefined();
    c.call_rooted(callback, undefined, &[reported])
}

pub(crate) fn socket_final(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let callback = arg(c, args, 0);
    let undefined = c.undefined();
    match crate::modules::stream_shared_vm::attempt(invoke(c, "end", &[this]))? {
        Ok(_) => c.call_rooted(callback, undefined, &[]),
        Err(error) => c.call_rooted(callback, undefined, &[error]),
    }
}

pub(crate) fn socket_destroy_handle(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (error, callback) = (arg(c, args, 0), arg(c, args, 1));
    invoke_or_callback(c, "destroy", &[this, error, callback], callback)?;
    Ok(c.undefined())
}
