//! The EventEmitter prototype methods: each passes `this` and its arguments to the shared
//! listener operations.
use super::*;
use crate::host::shared_vm::{MarkedOperation, marked_operation};

/// `EventEmitter.prototype`'s methods, as `(name, operation, length)`; each passes `this`
/// and its arguments to its operation.
pub(super) const PROTOTYPE_METHODS: &[(&str, MarkedOperation, u32)] = &[
    ("eventNames", marked_operation!("emitterProtoEventNames"), 0),
    ("listeners", marked_operation!("emitterProtoListeners"), 1),
    (
        "rawListeners",
        marked_operation!("emitterProtoRawListeners"),
        1,
    ),
    (
        "listenerCount",
        marked_operation!("emitterProtoListenerCount"),
        2,
    ),
    (
        "addListener",
        marked_operation!("emitterProtoAddListener"),
        2,
    ),
    (
        "prependListener",
        marked_operation!("emitterProtoPrependListener"),
        2,
    ),
    ("once", marked_operation!("emitterProtoOnce"), 2),
    (
        "prependOnceListener",
        marked_operation!("emitterProtoPrependOnceListener"),
        2,
    ),
    (
        "removeListener",
        marked_operation!("emitterProtoRemoveListener"),
        2,
    ),
    (
        "removeAllListeners",
        marked_operation!("emitterProtoRemoveAllListeners"),
        1,
    ),
    ("emit", marked_operation!("emitterProtoEmit"), 1),
];

pub(crate) fn proto_event_names(
    c: &mut NativeContext<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let missing = c.undefined();
    names(c, missing, &[this])
}

pub(crate) fn proto_listeners(
    c: &mut NativeContext<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let (missing, event) = (c.undefined(), arg(c, args, 0));
    listeners(c, missing, &[this, event])
}

pub(crate) fn proto_raw_listeners(
    c: &mut NativeContext<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let (missing, event) = (c.undefined(), arg(c, args, 0));
    raw_listeners(c, missing, &[this, event])
}

pub(crate) fn proto_listener_count(
    c: &mut NativeContext<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let (missing, event, listener) = (c.undefined(), arg(c, args, 0), arg(c, args, 1));
    count(c, missing, &[this, event, listener])
}

fn proto_add(
    c: &mut NativeContext<'_>,
    this: RootId,
    args: &[RootId],
    prepend: bool,
) -> Result<RootId, RootedError> {
    let (missing, event, listener) = (c.undefined(), arg(c, args, 0), arg(c, args, 1));
    let prepend = c.boolean(prepend);
    add_listener(c, missing, &[this, event, listener, prepend])
}

pub(crate) fn proto_add_listener(
    c: &mut NativeContext<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    proto_add(c, this, args, false)
}

pub(crate) fn proto_prepend_listener(
    c: &mut NativeContext<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    proto_add(c, this, args, true)
}

fn proto_once_with(
    c: &mut NativeContext<'_>,
    this: RootId,
    args: &[RootId],
    prepend: bool,
) -> Result<RootId, RootedError> {
    let (missing, event, listener) = (c.undefined(), arg(c, args, 0), arg(c, args, 1));
    let prepend = c.boolean(prepend);
    once(c, missing, &[this, event, listener, prepend])
}

pub(crate) fn proto_once(
    c: &mut NativeContext<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    proto_once_with(c, this, args, false)
}

pub(crate) fn proto_prepend_once_listener(
    c: &mut NativeContext<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    proto_once_with(c, this, args, true)
}

pub(crate) fn proto_remove_listener(
    c: &mut NativeContext<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let (missing, event, listener) = (c.undefined(), arg(c, args, 0), arg(c, args, 1));
    remove_listener(c, missing, &[this, event, listener])
}

pub(crate) fn proto_remove_all_listeners(
    c: &mut NativeContext<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let (missing, event) = (c.undefined(), arg(c, args, 0));
    let has_event = c.boolean(!args.is_empty());
    remove_all_listeners(c, missing, &[this, event, has_event])
}

pub(crate) fn proto_emit(
    c: &mut NativeContext<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let (missing, event) = (c.undefined(), arg(c, args, 0));
    let rest = c.array_rooted(args.get(1..).unwrap_or(&[]))?;
    emit(c, missing, &[this, event, rest])
}
