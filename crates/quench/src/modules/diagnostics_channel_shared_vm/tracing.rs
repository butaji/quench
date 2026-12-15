//! `TracingChannel`: its event channels and the subscriptions its handlers hold.

use super::*;
use crate::modules::event_target_shared_vm::{Attrs, Key};
use crate::modules::host_members::define_data;

/// `tracingChannel(nameOrChannels)`: `new TracingChannel(nameOrChannels)`.
pub(crate) fn tracing_channel(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let class = api_member(c, api::TRACING_CLASS)?;
    let source = arg(c, args, 0);
    c.construct_rooted(class, class, &[source])
}

/// `new TracingChannel(nameOrChannels)`: an event channel per trace event, each read-only:
/// `tracing:<name>:<event>` for a name, the object's own channel otherwise.
pub(crate) fn tracing_constructor(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Outcome {
    crate::modules::util_shared_vm::require_new(c, "TracingChannel", None)?;
    let source = arg(c, args, 0);
    let prefix = c.string_text(source)?;
    for &event in TRACE_EVENTS {
        let channel = event_channel(c, source, prefix.as_deref(), event)?;
        let key = c.string_rooted(event);
        define_data(c, receiver, &[(Key::Rooted(key), channel)], Attrs::of(&[]))?;
    }
    Ok(c.undefined())
}

/// The event channel `tracingChannel` gives `event`: named from the string `prefix`, else read
/// from the object `source`, which must hold channels.
fn event_channel(
    c: &mut Context<'_>,
    source: RootId,
    prefix: Option<&str>,
    event: &str,
) -> Outcome {
    match prefix {
        Some(prefix) => {
            let name = c.string_rooted(&format!("tracing:{prefix}:{event}"));
            channel_named(c, name)
        }
        None if c.value_type_rooted(source) == Some(ValueType::Object)
            && !is_nullish(c, source) =>
        {
            let channel = get(c, source, event)?;
            if !is_channel(c, channel)? {
                return Err(crate::modules::util_shared_vm::argument_type_error(
                    c,
                    channel,
                    &format!("nameOrChannels.{event}"),
                    "Channel",
                )?);
            }
            Ok(channel)
        }
        None => Err(
            crate::modules::util_shared_vm::argument_type_error_with_expected(
                c,
                source,
                "nameOrChannels",
                "of type string or an instance of TracingChannel or Object",
            )?,
        ),
    }
}

/// `get hasSubscribers`: the first event channel's truthy `hasSubscribers`, else the last's.
pub(crate) fn tracing_has_subscribers(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Outcome {
    let mut answer = c.undefined();
    for &event in TRACE_EVENTS {
        let channel = get(c, receiver, event)?;
        answer = if is_nullish(c, channel) {
            c.undefined()
        } else {
            get(c, channel, "hasSubscribers")?
        };
        if c.truthy_rooted(answer)? {
            break;
        }
    }
    Ok(answer)
}

/// The event channels a handler table names, each with its handler.
fn handled_events(
    c: &mut Context<'_>,
    receiver: RootId,
    handlers: RootId,
) -> Result<Vec<(RootId, RootId)>, RootedError> {
    let mut handled = Vec::new();
    for &event in TRACE_EVENTS {
        let handler = get(c, handlers, event)?;
        if !c.truthy_rooted(handler)? {
            continue;
        }
        let channel = get(c, receiver, event)?;
        if !is_nullish(c, channel) {
            handled.push((channel, handler));
        }
    }
    Ok(handled)
}

/// `subscribe(handlers)`: each handler subscribes to its event's channel.
pub(crate) fn tracing_subscribe(c: &mut Context<'_>, receiver: RootId, args: &[RootId]) -> Outcome {
    let handlers = arg(c, args, 0);
    for (channel, handler) in handled_events(c, receiver, handlers)? {
        call_method(c, channel, "subscribe", &[handler])?;
    }
    Ok(c.undefined())
}

/// `unsubscribe(handlers)`: whether every handler was subscribed to its event's channel.
pub(crate) fn tracing_unsubscribe(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Outcome {
    let handlers = arg(c, args, 0);
    let mut done = true;
    for (channel, handler) in handled_events(c, receiver, handlers)? {
        let removed = call_method(c, channel, "unsubscribe", &[handler])?;
        done &= c.truthy_rooted(removed)?;
    }
    Ok(c.boolean(done))
}
