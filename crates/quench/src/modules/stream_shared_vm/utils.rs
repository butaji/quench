//! `internal/streams/utils`: what a value is as a stream, and how far it has come; the
//! readable and writable accessors on the stream prototypes; abort-signal wiring.

use super::errors;
use super::state::{self, bits, change, writable as w};
use super::{eos, intrinsic, put_bool, put_number, truthy_member, Slot};
use crate::host::shared_vm::marked_operation;
use crate::modules::event_target_shared_vm::{install_members, Attrs, Member, Method, MethodData};
use crate::modules::js::{
    arg, call_method, captures, closure, get, is_nullish, is_undefined, put, Context, Outcome,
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

/// Evaluates one predicate from `(subject, second)`, the call's first two arguments.
type Evaluate = fn(&mut Context<'_>, RootId, RootId) -> Outcome;

/// Every predicate `internal/streams/utils` exports, with its evaluation.
const PREDICATES: &[(&str, Evaluate)] = &[
    ("isDestroyed", |c, s, _| tri_predicate(c, s, is_destroyed)),
    ("isDisturbed", |c, s, _| bool_predicate(c, s, is_disturbed)),
    ("isErrored", |c, s, _| bool_predicate(c, s, is_errored)),
    ("isReadable", |c, s, _| tri_predicate(c, s, is_readable)),
    ("isWritable", |c, s, _| tri_predicate(c, s, is_writable)),
    ("isFinished", finished),
    ("isIterable", |c, s, second| {
        strict_bool(c, s, second, is_iterable)
    }),
    ("isReadableNodeStream", readable_node_stream),
    ("isWritableNodeStream", |c, s, _| {
        bool_predicate(c, s, is_writable_node_stream)
    }),
    ("isDuplexNodeStream", |c, s, _| {
        bool_predicate(c, s, is_duplex_node_stream)
    }),
    ("isNodeStream", |c, s, _| {
        bool_predicate(c, s, is_node_stream)
    }),
    ("isReadableEnded", |c, s, _| {
        tri_predicate(c, s, is_readable_ended)
    }),
    ("isReadableFinished", |c, s, second| {
        strict_tri(c, s, second, is_readable_finished)
    }),
    ("isReadableErrored", |c, s, _| readable_errored(c, s)),
    ("isWritableEnded", |c, s, _| {
        tri_predicate(c, s, is_writable_ended)
    }),
    ("isWritableFinished", |c, s, second| {
        strict_tri(c, s, second, is_writable_finished)
    }),
    ("isWritableErrored", |c, s, _| writable_errored(c, s)),
    ("isClosed", |c, s, _| is_closed(c, s)),
    ("willEmitClose", |c, s, _| {
        tri_predicate(c, s, will_emit_close)
    }),
    ("isServerRequest", |c, s, _| {
        bool_predicate(c, s, is_server_request)
    }),
    ("isServerResponse", |c, s, _| {
        bool_predicate(c, s, is_server_response)
    }),
    ("isReadableStream", |c, s, _| {
        bool_predicate(c, s, is_readable_stream)
    }),
    ("isWritableStream", |c, s, _| {
        bool_predicate(c, s, is_writable_stream)
    }),
    ("isTransformStream", |c, s, _| {
        bool_predicate(c, s, is_transform_stream)
    }),
    ("isWebStream", |c, s, _| bool_predicate(c, s, is_web_stream)),
];

fn bool_predicate(
    c: &mut Context<'_>,
    subject: RootId,
    test: fn(&mut Context<'_>, RootId) -> Result<bool, RootedError>,
) -> Outcome {
    let value = test(c, subject)?;
    Ok(c.boolean(value))
}

fn tri_predicate(
    c: &mut Context<'_>,
    subject: RootId,
    test: fn(&mut Context<'_>, RootId) -> Result<Tri, RootedError>,
) -> Outcome {
    let value = test(c, subject)?;
    Ok(tri(c, value))
}

fn strict_bool(
    c: &mut Context<'_>,
    subject: RootId,
    second: RootId,
    test: fn(&mut Context<'_>, RootId, Option<bool>) -> Result<bool, RootedError>,
) -> Outcome {
    let strict = as_bool(c, second);
    let value = test(c, subject, strict)?;
    Ok(c.boolean(value))
}

fn strict_tri(
    c: &mut Context<'_>,
    subject: RootId,
    second: RootId,
    test: fn(&mut Context<'_>, RootId, Option<bool>) -> Result<Tri, RootedError>,
) -> Outcome {
    let strict = as_bool(c, second);
    let value = test(c, subject, strict)?;
    Ok(tri(c, value))
}

fn finished(c: &mut Context<'_>, subject: RootId, second: RootId) -> Outcome {
    let options = (!is_undefined(c, second)).then_some(second);
    let value = is_finished(c, subject, options)?;
    Ok(tri(c, value))
}

fn readable_node_stream(c: &mut Context<'_>, subject: RootId, second: RootId) -> Outcome {
    let strict = c.truthy_rooted(second)?;
    let value = is_readable_node_stream(c, subject, strict)?;
    Ok(c.boolean(value))
}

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
    names: &[&'static str],
) -> Result<(), RootedError> {
    let members = names
        .iter()
        .map(|name| {
            let index = PREDICATES
                .iter()
                .position(|(candidate, _)| candidate == name)
                .expect("listed predicate");
            Member::Method(Method::named(
                name,
                marked_operation!("streamPredicate"),
                MethodData::Index(index as f64),
            ))
        })
        .collect::<Vec<_>>();
    install_members(c, target, &members, Attrs::ENUMERABLE, &[])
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
    PREDICATES[index].1(c, subject, second)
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
