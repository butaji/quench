//! Finished queries reaching guest code: `caresDrain` calls one request's `oncomplete` with its
//! outcome, as Node's `ReqWrap::MakeCallback` does, and the guest values of an answer are built
//! here.

use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use super::answers::{self, Answer, Field, Item, Reply, Status};
use super::requests::Pending;
use crate::modules::js::Context;
use quench_runtime::{RootId, RootedError};
use std::cell::RefCell;

/// `caresDrain()`: call one finished request's `oncomplete`; `false` when none is ready.
pub(crate) fn drain(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
    let shared = super::state(c);
    let Some((pending, outcome)) = next_delivery(&shared) else {
        return Ok(c.boolean(false));
    };
    let request = pending.request;
    let args = callback_args(c, outcome)?;
    let key = c.string_rooted("oncomplete");
    let result = c
        .get_property_rooted(request, key)
        .and_then(|callback| c.call_rooted(callback, request, &args));
    c.release_root(request);
    result?;
    Ok(c.boolean(true))
}

/// The next completion whose request is still pending, with that request; `None` when no
/// completion is ready.
fn next_delivery(
    shared: &RefCell<crate::host::SharedNodeState>,
) -> Option<(Pending, Result<Reply, Status>)> {
    loop {
        let completion = shared
            .borrow()
            .modules
            .dns_channels
            .completions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .pop_front()?;
        // A cancelled query's late result finds its request already completed.
        if let Some(pending) = shared
            .borrow_mut()
            .modules
            .dns_channels
            .pending
            .remove(&completion.request)
        {
            return Some((pending, completion.outcome));
        }
    }
}

/// The arguments `oncomplete` receives: `(0, answer[, ttls])` for a reply, `(code)` for a failure.
fn callback_args(
    c: &mut Context<'_>,
    outcome: Result<Reply, Status>,
) -> Result<Vec<RootId>, RootedError> {
    Ok(match outcome {
        Ok(reply) => {
            let mut args = vec![c.number(0.0), answer(c, reply.answer)?];
            if let Some(ttls) = reply.ttls {
                let ttls = ttls
                    .into_iter()
                    .map(|ttl| c.number(f64::from(ttl)))
                    .collect::<Vec<_>>();
                args.push(c.array_rooted(&ttls)?);
            }
            args
        }
        Err(status) => vec![c.string_rooted(status.code())],
    })
}

fn field(c: &mut Context<'_>, field: Field) -> Result<RootId, RootedError> {
    Ok(match field {
        Field::Text(text) => c.string_rooted(&text),
        Field::Number(number) => c.number(number),
        Field::Undefined => c.undefined(),
        Field::Strings(strings) => {
            let strings = strings
                .iter()
                .map(|text| c.string_rooted(text))
                .collect::<Vec<_>>();
            c.array_rooted(&strings)?
        }
        Field::ArrayBuffer(bytes) => {
            let view = c.uint8_array_rooted(&bytes)?;
            let key = c.string_rooted("buffer");
            c.get_property_rooted(view, key)?
        }
    })
}

fn object(c: &mut Context<'_>, properties: answers::Object) -> Result<RootId, RootedError> {
    let object = c.object_rooted()?;
    for (name, value) in properties {
        let key = c.string_rooted(&name);
        let value = field(c, value)?;
        install_members(
            c,
            object,
            &[
                Member::Data(Key::Rooted(key), DataValue::Capture(0)),
            ],
            Attrs::ENUMERABLE,
            &[value],
        )?;
    }
    Ok(object)
}

fn answer(c: &mut Context<'_>, answer: Answer) -> Result<RootId, RootedError> {
    let items = match answer {
        Answer::Object(properties) => return object(c, properties),
        Answer::List(items) => items,
    };
    let array = c.array_rooted(&[])?;
    for (index, item) in items.into_iter().enumerate() {
        let value = match item {
            None => continue,
            Some(Item::Text(text)) => c.string_rooted(&text),
            Some(Item::Strings(strings)) => field(c, Field::Strings(strings))?,
            Some(Item::Object(properties)) => object(c, properties)?,
        };
        let key = c.string_rooted(&index.to_string());
        install_members(
            c,
            array,
            &[
                Member::Data(Key::Rooted(key), DataValue::Capture(0)),
            ],
            Attrs::ENUMERABLE,
            &[value],
        )?;
    }
    Ok(array)
}
