//! `internal/streams/utils`: what a value is as a stream, and how far it has come; the
//! readable and writable accessors on the stream prototypes; abort-signal wiring.

use super::errors;
use super::state::{self, bits, change, writable as w};
use super::{Slot, define_accessor, eos, intrinsic, put_bool, put_number, truthy_member};
use crate::modules::js::{
    Context, Outcome, arg, call_method, captures, closure, get, is_nullish, is_undefined, put,
};
use quench_runtime::{RootId, RootedError};

#[path = "utils/abort.rs"]
mod abort;
#[path = "utils/accessors.rs"]
mod accessors;
#[path = "utils/classify.rs"]
mod classify;
#[path = "utils/status.rs"]
mod status;

pub(crate) use abort::*;
pub(crate) use accessors::*;
pub(crate) use classify::*;
pub(crate) use status::*;

/// `true`, `false`, or Node's `null` for "not that kind of stream".
pub(crate) type Tri = Option<bool>;

fn has_function(c: &mut Context<'_>, object: RootId, name: &str) -> Result<bool, RootedError> {
    let value = get(c, object, name)?;
    c.is_callable_rooted(value)
}

/// `object?.[name]`.
fn optional(c: &mut Context<'_>, object: RootId, name: &str) -> Outcome {
    if is_nullish(c, object) {
        Ok(c.undefined())
    } else {
        get(c, object, name)
    }
}

fn is_false(c: &mut Context<'_>, value: RootId) -> bool {
    c.rooted_value(value).and_then(|value| value.as_bool()) == Some(false)
}

fn as_bool(c: &Context<'_>, value: RootId) -> Option<bool> {
    c.rooted_value(value).and_then(|value| value.as_bool())
}

/// A predicate `internal/streams/utils` exports, called through one dispatching operation.
#[derive(Clone, Copy)]
enum Predicate {
    IsDestroyed,
    IsDisturbed,
    IsErrored,
    IsReadable,
    IsWritable,
    IsFinished,
    IsIterable,
    IsReadableNodeStream,
    IsWritableNodeStream,
    IsDuplexNodeStream,
    IsNodeStream,
    IsReadableEnded,
    IsReadableFinished,
    IsReadableErrored,
    IsWritableEnded,
    IsWritableFinished,
    IsWritableErrored,
    IsClosed,
    WillEmitClose,
    IsServerRequest,
    IsServerResponse,
    IsReadableStream,
    IsWritableStream,
    IsTransformStream,
    IsWebStream,
}

const PREDICATES: &[(&str, Predicate)] = &[
    ("isDestroyed", Predicate::IsDestroyed),
    ("isDisturbed", Predicate::IsDisturbed),
    ("isErrored", Predicate::IsErrored),
    ("isReadable", Predicate::IsReadable),
    ("isWritable", Predicate::IsWritable),
    ("isFinished", Predicate::IsFinished),
    ("isIterable", Predicate::IsIterable),
    ("isReadableNodeStream", Predicate::IsReadableNodeStream),
    ("isWritableNodeStream", Predicate::IsWritableNodeStream),
    ("isDuplexNodeStream", Predicate::IsDuplexNodeStream),
    ("isNodeStream", Predicate::IsNodeStream),
    ("isReadableEnded", Predicate::IsReadableEnded),
    ("isReadableFinished", Predicate::IsReadableFinished),
    ("isReadableErrored", Predicate::IsReadableErrored),
    ("isWritableEnded", Predicate::IsWritableEnded),
    ("isWritableFinished", Predicate::IsWritableFinished),
    ("isWritableErrored", Predicate::IsWritableErrored),
    ("isClosed", Predicate::IsClosed),
    ("willEmitClose", Predicate::WillEmitClose),
    ("isServerRequest", Predicate::IsServerRequest),
    ("isServerResponse", Predicate::IsServerResponse),
    ("isReadableStream", Predicate::IsReadableStream),
    ("isWritableStream", Predicate::IsWritableStream),
    ("isTransformStream", Predicate::IsTransformStream),
    ("isWebStream", Predicate::IsWebStream),
];

/// The predicates `stream` itself exports.
pub(crate) const PUBLIC_PREDICATES: &[&str] = &[
    "isDestroyed",
    "isDisturbed",
    "isErrored",
    "isReadable",
    "isWritable",
];

/// Installs predicates by name, each a function over `streamPredicate`.
pub(crate) fn define_predicates(
    c: &mut Context<'_>,
    target: RootId,
    names: &[&str],
) -> Result<(), RootedError> {
    for name in names {
        let index = PREDICATES
            .iter()
            .position(|(candidate, _)| candidate == name)
            .expect("listed predicate");
        let data = c.number(index as f64);
        let function = c.host_function_named_with_data(
            crate::host::shared_vm::operation!("streamPredicate"),
            name,
            data,
        )?;
        let key = c.string_rooted(name);
        c.define_data_property_rooted(target, key, function, true, true, true)?;
    }
    Ok(())
}

/// A `Tri` as the value Node returns.
pub(crate) fn tri(c: &mut Context<'_>, value: Tri) -> RootId {
    match value {
        Some(value) => c.boolean(value),
        None => c.null(),
    }
}

/// The dispatching operation behind every exported predicate.
pub(crate) fn predicate(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let data = c.host_function_data()?;
    let index = c.to_number(data)? as usize;
    let (subject, second) = (arg(c, args, 0), arg(c, args, 1));
    let boolean = |c: &mut Context<'_>, value: bool| Ok(c.boolean(value));
    match PREDICATES[index].1 {
        Predicate::IsDestroyed => Ok(is_destroyed(c, subject).map(|value| tri(c, value))?),
        Predicate::IsDisturbed => {
            let value = is_disturbed(c, subject)?;
            boolean(c, value)
        }
        Predicate::IsErrored => {
            let value = is_errored(c, subject)?;
            boolean(c, value)
        }
        Predicate::IsReadable => Ok(is_readable(c, subject).map(|value| tri(c, value))?),
        Predicate::IsWritable => Ok(is_writable(c, subject).map(|value| tri(c, value))?),
        Predicate::IsFinished => {
            let options = (!is_undefined(c, second)).then_some(second);
            Ok(is_finished(c, subject, options).map(|value| tri(c, value))?)
        }
        Predicate::IsIterable => {
            let asynchronous = as_bool(c, second);
            let value = is_iterable(c, subject, asynchronous)?;
            boolean(c, value)
        }
        Predicate::IsReadableNodeStream => {
            let strict = c.truthy_rooted(second)?;
            let value = is_readable_node_stream(c, subject, strict)?;
            boolean(c, value)
        }
        Predicate::IsWritableNodeStream => {
            let value = is_writable_node_stream(c, subject)?;
            boolean(c, value)
        }
        Predicate::IsDuplexNodeStream => {
            let value = is_duplex_node_stream(c, subject)?;
            boolean(c, value)
        }
        Predicate::IsNodeStream => {
            let value = is_node_stream(c, subject)?;
            boolean(c, value)
        }
        Predicate::IsReadableEnded => Ok(is_readable_ended(c, subject).map(|value| tri(c, value))?),
        Predicate::IsReadableFinished => {
            let strict = as_bool(c, second);
            Ok(is_readable_finished(c, subject, strict).map(|value| tri(c, value))?)
        }
        Predicate::IsReadableErrored => readable_errored(c, subject),
        Predicate::IsWritableEnded => Ok(is_writable_ended(c, subject).map(|value| tri(c, value))?),
        Predicate::IsWritableFinished => {
            let strict = as_bool(c, second);
            Ok(is_writable_finished(c, subject, strict).map(|value| tri(c, value))?)
        }
        Predicate::IsWritableErrored => writable_errored(c, subject),
        Predicate::IsClosed => is_closed(c, subject),
        Predicate::WillEmitClose => Ok(will_emit_close(c, subject).map(|value| tri(c, value))?),
        Predicate::IsServerRequest => {
            let value = is_server_request(c, subject)?;
            boolean(c, value)
        }
        Predicate::IsServerResponse => {
            let value = is_server_response(c, subject)?;
            boolean(c, value)
        }
        Predicate::IsReadableStream => {
            let value = is_readable_stream(c, subject)?;
            boolean(c, value)
        }
        Predicate::IsWritableStream => {
            let value = is_writable_stream(c, subject)?;
            boolean(c, value)
        }
        Predicate::IsTransformStream => {
            let value = is_transform_stream(c, subject)?;
            boolean(c, value)
        }
        Predicate::IsWebStream => {
            let value = is_web_stream(c, subject)?;
            boolean(c, value)
        }
    }
}

/// `internal/streams/utils`' predicates and constants.
pub(crate) fn define_utils_exports(c: &mut Context<'_>, module: RootId) -> Result<(), RootedError> {
    let names: Vec<&str> = PREDICATES.iter().map(|(name, _)| *name).collect();
    define_predicates(c, module, &names)?;
    let intrinsics = intrinsic(c, |i| *i)?;
    for (name, slot) in [
        ("kOnConstructed", Slot::OnConstructed),
        ("kIsDestroyed", Slot::IsDestroyed),
        ("kIsDisturbed", Slot::IsDisturbed),
        ("kIsErrored", Slot::IsErrored),
        ("kIsReadable", Slot::IsReadable),
        ("kIsWritable", Slot::IsWritable),
        ("kState", Slot::State),
    ] {
        put(c, module, name, intrinsics.slot(slot))?;
    }
    for (name, bit) in [
        ("kObjectMode", state::OBJECT_MODE),
        ("kErrorEmitted", state::ERROR_EMITTED),
        ("kAutoDestroy", state::AUTO_DESTROY),
        ("kEmitClose", state::EMIT_CLOSE),
        ("kDestroyed", state::DESTROYED),
        ("kClosed", state::CLOSED),
        ("kCloseEmitted", state::CLOSE_EMITTED),
        ("kErrored", state::ERRORED),
        ("kConstructed", state::CONSTRUCTED),
    ] {
        put_number(c, module, name, f64::from(bit))?;
    }
    Ok(())
}
