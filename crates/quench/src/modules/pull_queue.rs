//! The push-to-pull queue behind an async iterator over an emitter's events (`events.on`,
//! readline's lines). Values pushed by the emitter's listeners wait in a queue until a
//! `next()` takes them, a `next()` that finds none waits for the next push, and an error or
//! the end settles the waiting `next()`s and removes the listeners.
//!
//! The queue's state is a null-prototype object so that every value it holds stays rooted.
//! An iterator supplies only how its emitter reports being paused ([`Flow`]).
use super::event_target_shared_vm::{api, flag, put_flag};
use crate::modules::js::{Context, Outcome, get, is_undefined, new_resolved, put, rejected};
use crate::modules::stream_shared_vm::{iterator_result, number, truthy_member};
use quench_runtime::{RootId, RootedError};

/// The fields of a queue's state object.
pub(crate) mod field {
    pub(crate) use crate::modules::keys::EMITTER;
    pub(crate) const EVENTS: &str = "events";
    pub(crate) use crate::modules::keys::ERROR;
    pub(crate) use crate::modules::keys::WAITERS;
    pub(crate) const LISTENERS: &str = "listeners";
    pub(crate) const HAS_ERROR: &str = "hasError";
    pub(crate) const FINISHED: &str = "finished";
    pub(crate) const PAUSED: &str = "paused";
    pub(crate) const HIGH: &str = "highWaterMark";
    pub(crate) const LOW: &str = "lowWaterMark";
    pub(crate) const DISPOSABLE: &str = "disposable";
}

/// Where the emitter's paused state lives.
#[derive(Clone, Copy)]
pub(crate) enum Flow {
    /// The queue's own flag, set by its pauses and resumes.
    Flag,
    /// The emitter's `paused` property, which the emitter keeps itself.
    Property,
}

/// A queue, by the state object its iterator's methods and listeners share.
#[derive(Clone, Copy)]
pub(crate) struct PullQueue {
    pub(crate) state: RootId,
    flow: Flow,
}

impl PullQueue {
    /// The queue whose state is `state`.
    pub(crate) fn at(state: RootId, flow: Flow) -> Self {
        Self { state, flow }
    }

    /// A new queue over `emitter`, which it pauses past `high` queued values and resumes
    /// below `low`.
    pub(crate) fn new(
        c: &mut Context<'_>,
        emitter: RootId,
        flow: Flow,
        high: f64,
        low: f64,
    ) -> Result<Self, RootedError> {
        let state = c.null_object_rooted()?;
        put(c, state, field::EMITTER, emitter)?;
        for key in [field::EVENTS, field::WAITERS, field::LISTENERS] {
            let list = c.array_rooted(&[])?;
            put(c, state, key, list)?;
        }
        for key in [field::HAS_ERROR, field::FINISHED, field::PAUSED] {
            put_flag(c, state, key, false)?;
        }
        for (key, value) in [(field::HIGH, high), (field::LOW, low)] {
            let value = c.number(value);
            put(c, state, key, value)?;
        }
        Ok(Self::at(state, flow))
    }

    /// Listens for `name` on the emitter with `handler`, and remembers it for `close`.
    pub(crate) fn listen(
        &self,
        c: &mut Context<'_>,
        name: RootId,
        handler: RootId,
    ) -> Result<(), RootedError> {
        let emitter = get(c, self.state, field::EMITTER)?;
        add_listener(c, emitter, name, handler, false)?;
        let entry = c.array_rooted(&[emitter, name, handler])?;
        let listeners = get(c, self.state, field::LISTENERS)?;
        let push = get(c, listeners, "push")?;
        c.call_rooted(push, listeners, &[entry])?;
        Ok(())
    }

    /// A pushed value: it settles the oldest waiting `next()`, or else queues and pauses the
    /// emitter past the high water mark.
    pub(crate) fn push(&self, c: &mut Context<'_>, value: RootId) -> Result<(), RootedError> {
        match self.shift(c, field::WAITERS)? {
            Some(waiter) => {
                let result = iterator_result(c, value, false)?;
                c.resolve_promise_rooted(waiter, result)?;
            }
            None => {
                let size = self.push_to(c, field::EVENTS, value)?;
                if !self.paused(c)? && size > number(c, self.state, field::HIGH)? {
                    self.pause(c)?;
                }
            }
        }
        Ok(())
    }

    /// An error: it rejects the oldest waiting `next()`, or else waits for one; then the
    /// iteration closes.
    pub(crate) fn fail(&self, c: &mut Context<'_>, error: RootId) -> Result<(), RootedError> {
        match self.shift(c, field::WAITERS)? {
            Some(waiter) => c.reject_promise_rooted(waiter, error)?,
            None => {
                put(c, self.state, field::ERROR, error)?;
                put_flag(c, self.state, field::HAS_ERROR, true)?;
            }
        }
        self.close(c)?;
        Ok(())
    }

    /// `next()`: a queued value, then a pending error, then completion, else a wait.
    pub(crate) fn next(&self, c: &mut Context<'_>) -> Outcome {
        if let Some(value) = self.shift(c, field::EVENTS)? {
            if self.paused(c)? && self.len(c, field::EVENTS)? < number(c, self.state, field::LOW)? {
                self.resume(c)?;
            }
            let result = iterator_result(c, value, false)?;
            return new_resolved(c, result);
        }
        if flag(c, self.state, field::HAS_ERROR)? {
            put_flag(c, self.state, field::HAS_ERROR, false)?;
            let error = get(c, self.state, field::ERROR)?;
            return rejected(c, error);
        }
        if flag(c, self.state, field::FINISHED)? {
            return self.close(c);
        }
        let promise = c.pending_promise_rooted()?;
        self.push_to(c, field::WAITERS, promise)?;
        Ok(promise)
    }

    /// Ends the iteration: the disposable is disposed, the listeners are removed, and every
    /// waiting `next()` completes. The result is the completed `next()`.
    pub(crate) fn close(&self, c: &mut Context<'_>) -> Outcome {
        let disposable = get(c, self.state, field::DISPOSABLE)?;
        if !is_undefined(c, disposable) {
            let data = api(c)?;
            let key = get(c, data, "disposeKey")?;
            let dispose = c.get_property_rooted(disposable, key)?;
            c.call_rooted(dispose, disposable, &[])?;
            let undefined = c.undefined();
            put(c, self.state, field::DISPOSABLE, undefined)?;
        }
        let listeners = get(c, self.state, field::LISTENERS)?;
        for entry in c.array_like_values_rooted(listeners)? {
            let parts = c.array_like_values_rooted(entry)?;
            if let [emitter, name, handler] = parts[..] {
                remove_listener(c, emitter, name, handler)?;
            }
        }
        let empty = c.array_rooted(&[])?;
        put(c, self.state, field::LISTENERS, empty)?;
        put_flag(c, self.state, field::FINISHED, true)?;
        let undefined = c.undefined();
        while let Some(waiter) = self.shift(c, field::WAITERS)? {
            let done = iterator_result(c, undefined, true)?;
            c.resolve_promise_rooted(waiter, done)?;
        }
        let done = iterator_result(c, undefined, true)?;
        new_resolved(c, done)
    }

    fn paused(&self, c: &mut Context<'_>) -> Result<bool, RootedError> {
        match self.flow {
            Flow::Flag => flag(c, self.state, field::PAUSED),
            Flow::Property => {
                let emitter = get(c, self.state, field::EMITTER)?;
                truthy_member(c, emitter, "paused")
            }
        }
    }

    fn pause(&self, c: &mut Context<'_>) -> Result<(), RootedError> {
        if let Flow::Flag = self.flow {
            put_flag(c, self.state, field::PAUSED, true)?;
        }
        self.call_emitter(c, "pause")
    }

    fn resume(&self, c: &mut Context<'_>) -> Result<(), RootedError> {
        self.call_emitter(c, "resume")?;
        if let Flow::Flag = self.flow {
            put_flag(c, self.state, field::PAUSED, false)?;
        }
        Ok(())
    }

    fn call_emitter(&self, c: &mut Context<'_>, method: &str) -> Result<(), RootedError> {
        let emitter = get(c, self.state, field::EMITTER)?;
        let call = get(c, emitter, method)?;
        c.call_rooted(call, emitter, &[])?;
        Ok(())
    }

    /// The oldest entry of the list at `key`, removed.
    fn shift(&self, c: &mut Context<'_>, key: &str) -> Result<Option<RootId>, RootedError> {
        let list = get(c, self.state, key)?;
        if number(c, list, "length")? == 0.0 {
            return Ok(None);
        }
        let shift = get(c, list, "shift")?;
        c.call_rooted(shift, list, &[]).map(Some)
    }

    fn len(&self, c: &mut Context<'_>, key: &str) -> Result<f64, RootedError> {
        let list = get(c, self.state, key)?;
        number(c, list, "length")
    }

    /// Appends to the list at `key`; the list's length after the append.
    fn push_to(&self, c: &mut Context<'_>, key: &str, value: RootId) -> Result<f64, RootedError> {
        let list = get(c, self.state, key)?;
        let push = get(c, list, "push")?;
        let length = c.call_rooted(push, list, &[value])?;
        c.to_number(length)
    }
}

/// `callable` of `object[name]`: the method, when it is one.
pub(crate) fn callable(
    c: &mut Context<'_>,
    object: RootId,
    name: &str,
) -> Result<Option<RootId>, RootedError> {
    let method = get(c, object, name)?;
    Ok(c.is_callable_rooted(method)?.then_some(method))
}

fn invalid_emitter(c: &mut Context<'_>, emitter: RootId) -> RootedError {
    crate::modules::util_shared_vm::argument_type_error(c, emitter, "emitter", "EventEmitter")
        .unwrap_or_else(|error| error)
}

/// `eventTargetAgnosticAddListener`: `on`/`once` of an EventEmitter, else `addEventListener`
/// with `{ once, [kResistStopPropagation] }` when `once`.
pub(crate) fn add_listener(
    c: &mut Context<'_>,
    emitter: RootId,
    name: RootId,
    listener: RootId,
    once: bool,
) -> Result<(), RootedError> {
    if callable(c, emitter, "on")?.is_some() {
        let method = get(c, emitter, if once { "once" } else { "on" })?;
        c.call_rooted(method, emitter, &[name, listener])?;
    } else if let Some(add) = callable(c, emitter, "addEventListener")? {
        let options = if once {
            let data = api(c)?;
            get(c, data, "abortListenerOptions")?
        } else {
            c.undefined()
        };
        c.call_rooted(add, emitter, &[name, listener, options])?;
    } else {
        return Err(invalid_emitter(c, emitter));
    }
    Ok(())
}

/// `eventTargetAgnosticRemoveListener`.
pub(crate) fn remove_listener(
    c: &mut Context<'_>,
    emitter: RootId,
    name: RootId,
    listener: RootId,
) -> Result<(), RootedError> {
    if let Some(remove) = callable(c, emitter, "removeListener")? {
        c.call_rooted(remove, emitter, &[name, listener])?;
    } else if let Some(remove) = callable(c, emitter, "removeEventListener")? {
        c.call_rooted(remove, emitter, &[name, listener])?;
    } else {
        return Err(invalid_emitter(c, emitter));
    }
    Ok(())
}
