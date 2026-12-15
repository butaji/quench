//! Large path reads on native workers: the JS thread opens the file and checks its size, a
//! worker reads it, and the worker's wake drives a poll that delivers the reply through the
//! callback or promise settlement the synchronous API uses.
use super::api::{deliver_callback, deliver_promise, Reply};
use super::args::Encoding;
use super::failure::{self, Syscall};
use super::ops::{abortable, read_opened, read_value};
use crate::modules::js::{get, node_state, Context, Outcome};
use quench_runtime::{RootId, RootedError};
use std::io;
use std::sync::mpsc::{self, TryRecvError};
use crate::host::shared_vm::operation;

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

/// Running or finished worker reads by slot; a slot frees when its reply delivers.
#[derive(Default)]
pub(crate) struct Table {
    slots: Vec<Option<Pending>>,
    free: Vec<usize>,
}

struct Pending {
    delivery: Delivery,
    encoding: Encoding,
    receiver: mpsc::Receiver<io::Result<Vec<u8>>>,
}

impl Table {
    fn insert(&mut self, pending: Pending) -> usize {
        let Some(slot) = self.free.pop() else {
            self.slots.push(Some(pending));
            return self.slots.len() - 1;
        };
        self.slots[slot] = Some(pending);
        slot
    }

    /// The finished read of `slot`, freeing it, or `None` while the worker still reads.
    fn take_finished(&mut self, slot: usize) -> Option<(Delivery, Encoding, io::Result<Vec<u8>>)> {
        let pending = self.slots.get(slot)?.as_ref()?;
        let result = match pending.receiver.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err(io::Error::from(io::ErrorKind::BrokenPipe)),
        };
        let finished = (pending.delivery, pending.encoding, result);
        self.slots[slot] = None;
        self.free.push(slot);
        Some(finished)
    }
}

/// Reads `offload`'s file on a native worker and queues the poll that delivers the reply to
/// `target` (the callback, or the promise) once the worker has finished.
pub(crate) fn submit(
    c: &mut Context<'_>,
    offload: Offload,
    delivery: Delivery,
    target: RootId,
) -> Result<(), RootedError> {
    let (sender, receiver) = mpsc::channel();
    let file = offload.file;
    crate::modules::native_work::submit(move || {
        let _ = sender.send(read_opened(&file));
    })
    .map_err(RootedError::host)?;
    let pending = Pending {
        delivery,
        encoding: offload.encoding,
        receiver,
    };
    let slot = node_state(c).borrow_mut().native.fs_offload.insert(pending);
    let slot = c.number(slot as f64);
    let data = c.array_rooted(&[slot, target, offload.signal])?;
    queue_poll(c, data)
}

fn queue_poll(c: &mut Context<'_>, data: RootId) -> Result<(), RootedError> {
    let poll =
        c.host_function_with_data(operation!("fsOffloadPoll"), data)?;
    crate::modules::native_work::queue_worker_poll(c, poll)
}

/// The poll a worker read's wake runs: its reply once the worker has finished, else the poll
/// again.
pub(crate) fn poll(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let data = c.host_function_data()?;
    let slot = get(c, data, "0")?;
    let slot = c.to_number(slot)? as usize;
    let finished = node_state(c).borrow_mut().native.fs_offload.take_finished(slot);
    let Some((delivery, encoding, result)) = finished else {
        queue_poll(c, data)?;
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
