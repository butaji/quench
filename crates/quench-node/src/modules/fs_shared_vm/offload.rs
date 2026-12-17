//! Large path reads on native workers: the JS thread opens the file and checks its size, a
//! worker reads it, and the worker's wake drives a poll that delivers the reply through the
//! callback or promise settlement the synchronous API uses.
use super::api::{deliver_callback, deliver_promise, Reply};
use super::args::Encoding;
use super::failure::{self, Syscall};
use super::ops::{abortable, read_opened, read_value};
use crate::handle_table::HandleTable;
use crate::host::shared_vm::operation;
use crate::modules::js::{get, node_state, Context, Outcome};
use crate::modules::native_task_pool::{Completion, Disconnected};
use quench_runtime::{RootId, RootedError};
use std::io;

/// What a deferred call starts: its reply now, or a read a worker finishes.
pub(crate) enum Started {
    Now(Result<Reply, RootedError>),
    Later(Offload),
}

/// An opened file for a worker to read, the encoding of its value and the signal that
/// cancels the value until it is delivered.
pub(crate) struct Offload {
    pub(crate) file: std::fs::File,
    pub(crate) encoding: Encoding,
    pub(crate) signal: RootId,
}

/// The settlement a deferred reply takes: a callback's `(error, ...values)` or a promise's.
#[derive(Clone, Copy)]
pub(crate) enum Delivery {
    Callback,
    Promise,
}

/// A worker read in flight, or finished and awaiting delivery.
pub(crate) struct Pending {
    delivery: Delivery,
    encoding: Encoding,
    completion: Completion<io::Result<Vec<u8>>>,
}

/// The finished read of `handle`, freeing it, or `None` while the worker still reads.
fn take_finished(
    table: &mut HandleTable<Pending>,
    handle: u64,
) -> Option<(Delivery, Encoding, io::Result<Vec<u8>>)> {
    let result = table.get(handle)?.completion.poll()?;
    let pending = table.remove(handle)?;
    let result =
        result.unwrap_or_else(|Disconnected| Err(io::Error::from(io::ErrorKind::BrokenPipe)));
    Some((pending.delivery, pending.encoding, result))
}

/// Reads `offload`'s file on a native worker and queues the poll that delivers the reply to
/// `target` (the callback, or the promise) once the worker has finished.
pub(crate) fn submit(
    c: &mut Context<'_>,
    offload: Offload,
    delivery: Delivery,
    target: RootId,
) -> Result<(), RootedError> {
    let file = offload.file;
    let completion = crate::modules::native_work::submit_completion(move || read_opened(&file))
        .map_err(|error| RootedError::host(error.to_string()))?;
    let pending = Pending {
        delivery,
        encoding: offload.encoding,
        completion,
    };
    let slot = node_state(c).borrow_mut().native.fs_offload.insert(pending);
    let slot = c.number(slot as f64);
    let data = c.array_rooted(&[slot, target, offload.signal])?;
    crate::modules::native_work::queue_poll(c, operation!("fsOffloadPoll"), data)
}

/// The poll a worker read's wake runs: its reply once the worker has finished, else the poll
/// again.
pub(crate) fn poll(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let data = c.host_function_data()?;
    let slot = get(c, data, "0")?;
    let slot = c.to_number(slot)? as u64;
    let finished = take_finished(&mut node_state(c).borrow_mut().native.fs_offload, slot);
    let Some((delivery, encoding, result)) = finished else {
        crate::modules::native_work::queue_poll(c, operation!("fsOffloadPoll"), data)?;
        return Ok(c.undefined());
    };
    let target = get(c, data, "1")?;
    let signal = get(c, data, "2")?;
    let reply = failure::check(c, result, Syscall::bare("read"))
        .and_then(|bytes| read_value(c, encoding, bytes))
        .map(|value| abortable(c, value, signal));
    match delivery {
        Delivery::Callback => deliver_callback(c, Some(target), reply)?,
        Delivery::Promise => deliver_promise(c, target, reply)?,
    }
    Ok(c.undefined())
}
