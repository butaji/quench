//! `Request` (undici's `lib/web/fetch/request.js`).

#[path = "request/init.rs"]
mod init;

use super::body::{self, Consume};
use super::headers::{self, Guard};
use super::{Slot, private_slot, required, type_error};
use crate::modules::host_members::{captured, current, function, members};
use crate::modules::js::{Context, Outcome, arg, get, is_nullish, put};
use crate::modules::webstreams_shared_vm::{ClassMember, custom_inspect, install, literal, record};
use quench_runtime::{RootId, RootedError};

members!(
    Member,
    "fetchRequest",
    [
        Construct,
        Method,
        Url,
        Headers,
        Destination,
        Referrer,
        ReferrerPolicy,
        Mode,
        Credentials,
        Cache,
        Redirect,
        Integrity,
        Keepalive,
        IsReloadNavigation,
        IsHistoryNavigation,
        Signal,
        Body,
        BodyUsed,
        Duplex,
        Clone,
        Blob,
        ArrayBuffer,
        Text,
        Json,
        FormData,
        Bytes,
        Inspect,
        FollowAbort,
    ]
);

/// A request's fields.
pub(crate) mod field {
    pub(crate) use crate::modules::keys::BODY;
    pub(crate) use crate::modules::keys::HEADERS;
    pub(crate) use crate::modules::keys::HEADERS_STATE;
    pub(crate) use crate::modules::keys::METHOD;
    pub(crate) use crate::modules::keys::REDIRECT;
    pub(crate) use crate::modules::keys::SIGNAL;
    pub(crate) use crate::modules::keys::URL;
    pub(crate) const MODE: &str = "mode";
    pub(crate) const CREDENTIALS: &str = "credentials";
    pub(crate) const CACHE: &str = "cache";
    pub(crate) const REFERRER: &str = "referrer";
    pub(crate) const REFERRER_POLICY: &str = "referrerPolicy";
    pub(crate) const INTEGRITY: &str = "integrity";
    pub(crate) const KEEPALIVE: &str = "keepalive";
    pub(crate) const DUPLEX: &str = "duplex";
}
use field::*;

/// The getters' order on the prototype, which is also inspection's.
/// The getters inspection prints: the first entries of `MEMBERS`, which precede its methods.
const INSPECTED_GETTERS: usize = 15;

const MEMBERS: [ClassMember<Member>; 25] = [
    ClassMember::Getter("method", Member::Method),
    ClassMember::Getter("url", Member::Url),
    ClassMember::Getter("headers", Member::Headers),
    ClassMember::Getter("destination", Member::Destination),
    ClassMember::Getter("referrer", Member::Referrer),
    ClassMember::Getter("referrerPolicy", Member::ReferrerPolicy),
    ClassMember::Getter("mode", Member::Mode),
    ClassMember::Getter("credentials", Member::Credentials),
    ClassMember::Getter("cache", Member::Cache),
    ClassMember::Getter("redirect", Member::Redirect),
    ClassMember::Getter("integrity", Member::Integrity),
    ClassMember::Getter("keepalive", Member::Keepalive),
    ClassMember::Getter("isReloadNavigation", Member::IsReloadNavigation),
    ClassMember::Getter("isHistoryNavigation", Member::IsHistoryNavigation),
    ClassMember::Getter("signal", Member::Signal),
    ClassMember::Getter("body", Member::Body),
    ClassMember::Getter("bodyUsed", Member::BodyUsed),
    ClassMember::Getter("duplex", Member::Duplex),
    ClassMember::Method("clone", Member::Clone, 0),
    ClassMember::Method("blob", Member::Blob, 0),
    ClassMember::Method("arrayBuffer", Member::ArrayBuffer, 0),
    ClassMember::Method("text", Member::Text, 0),
    ClassMember::Method("json", Member::Json, 0),
    ClassMember::Method("formData", Member::FormData, 0),
    ClassMember::Method("bytes", Member::Bytes, 0),
];

pub(super) fn build(c: &mut Context<'_>) -> Outcome {
    let class = super::class(c, Member::Construct, "Request", 1, Member::Inspect)?;
    let prototype = get(c, class, "prototype")?;
    install(c, prototype, &MEMBERS)?;
    Ok(class)
}

pub(crate) fn slots(c: &mut Context<'_>, object: RootId) -> Outcome {
    match private_slot::read(c, object, Slot::Request)? {
        Some(state) => Ok(state),
        None => Err(super::illegal_invocation(c)),
    }
}

/// A new signal that follows `parent` (aborting when it does), as each Request owns.
fn follow_signal(c: &mut Context<'_>, parent: RootId) -> Outcome {
    let family = crate::modules::events_shared_vm::event_family(c)?;
    let class = get(c, family, "abortControllerCtor")?;
    let controller = c.construct_rooted(class, class, &[])?;
    let signal = get(c, controller, "signal")?;
    if is_nullish(c, parent) {
        return Ok(signal);
    }
    if crate::modules::abort_controller_shared_vm::aborted(c, parent)? {
        let reason = get(c, parent, "reason")?;
        crate::modules::abort_controller_shared_vm::abort(c, signal, reason)?;
        return Ok(signal);
    }
    let listener = function(c, Member::FollowAbort, "abort", &[signal, parent])?;
    let options = literal(c, &[], &[])?;
    let once = c.boolean(true);
    put(c, options, "once", once)?;
    let kind = c.string_rooted("abort");
    let add = get(c, parent, "addEventListener")?;
    c.call_rooted(add, parent, &[kind, listener, options])?;
    Ok(signal)
}

/// A RequestInit or ResponseInit member: `undefined` when there is no init object.
pub(super) fn init_member(c: &mut Context<'_>, init: RootId, name: &str) -> Outcome {
    if is_nullish(c, init) {
        Ok(c.undefined())
    } else {
        get(c, init, name)
    }
}

/// `new Request(input, init)` on `this`.
pub(crate) fn construct(
    c: &mut Context<'_>,
    this: RootId,
    input: RootId,
    init: RootId,
) -> Result<RootId, RootedError> {
    if !is_nullish(c, init) && !c.is_object_rooted(init)? && !c.is_callable_rooted(init)? {
        return Err(type_error(
            c,
            "Request constructor: Expected init (\"Argument 2\") to be an object.",
        ));
    }
    let input_state = private_slot::read(c, input, Slot::Request)?;
    let state = record(c, &[], &[])?;
    let (url, parent_signal) = init::seed(c, input, input_state, state)?;
    put(c, state, URL, url)?;
    init::apply_enums(c, init, state)?;
    init::apply_scalars(c, init, state)?;
    let own_signal = init::own_signal(c, init, parent_signal)?;
    put(c, state, SIGNAL, own_signal)?;
    let headers_state = init::attach_headers(c, state, init, input_state)?;
    init::attach_body(c, state, init, input_state, headers_state)?;
    private_slot::write(c, this, Slot::Request, state)?;
    Ok(state)
}

/// `new Request(input, init)` from the module: the request object.
pub(crate) fn create(c: &mut Context<'_>, input: RootId, init: RootId) -> Outcome {
    let object = super::bare_instance(c, super::table::REQUEST)?;
    construct(c, object, input, init)?;
    Ok(object)
}

fn consume(c: &mut Context<'_>, this: RootId, kind: Consume) -> Outcome {
    let state = match private_slot::read(c, this, Slot::Request)? {
        Some(state) => state,
        None => {
            let error = super::illegal_invocation(c);
            let error = crate::modules::webstreams_shared_vm::caught(error)?;
            return crate::modules::webstreams_shared_vm::rejected(c, error);
        }
    };
    let body = get(c, state, BODY)?;
    let headers_state = get(c, state, HEADERS_STATE)?;
    body::consume(c, body, headers_state, kind)
}

/// The request state `clone` copies: its fields, a copied header list and a following signal.
/// The body is cloned by the caller.
fn copy_state(c: &mut Context<'_>, state: RootId) -> Result<RootId, RootedError> {
    let copy = record(c, &[], &[])?;
    for name in [
        METHOD,
        URL,
        REDIRECT,
        MODE,
        CREDENTIALS,
        CACHE,
        REFERRER,
        REFERRER_POLICY,
        INTEGRITY,
        KEEPALIVE,
        DUPLEX,
    ] {
        let value = get(c, state, name)?;
        put(c, copy, name, value)?;
    }
    let source_headers = get(c, state, HEADERS_STATE)?;
    let (headers_object, headers_state) = headers::create(c, Guard::Request)?;
    for (name, value) in headers::raw_entries(c, source_headers)? {
        headers::append_raw(c, headers_state, &name, &value)?;
    }
    put(c, copy, HEADERS, headers_object)?;
    put(c, copy, HEADERS_STATE, headers_state)?;
    let signal = get(c, state, SIGNAL)?;
    let signal = follow_signal(c, signal)?;
    put(c, copy, SIGNAL, signal)?;
    Ok(copy)
}

fn clone(c: &mut Context<'_>, this: RootId) -> Outcome {
    let state = slots(c, this)?;
    let body = get(c, state, BODY)?;
    if body::unusable(c, body)? {
        return Err(type_error(
            c,
            "Request.clone: Body has already been consumed.",
        ));
    }
    let object = super::bare_instance(c, super::table::REQUEST)?;
    let copy = copy_state(c, state)?;
    let body = if is_nullish(c, body) {
        c.null()
    } else {
        body::clone(c, body)?
    };
    put(c, copy, BODY, body)?;
    private_slot::write(c, object, Slot::Request, copy)?;
    Ok(object)
}

/// The stored field each member reads, for the getters that read a field verbatim.
const FIELD_GETTERS: [(Member, &str); 12] = [
    (Member::Method, METHOD),
    (Member::Url, URL),
    (Member::Headers, HEADERS),
    (Member::ReferrerPolicy, REFERRER_POLICY),
    (Member::Mode, MODE),
    (Member::Credentials, CREDENTIALS),
    (Member::Cache, CACHE),
    (Member::Redirect, REDIRECT),
    (Member::Integrity, INTEGRITY),
    (Member::Keepalive, KEEPALIVE),
    (Member::Signal, SIGNAL),
    (Member::Duplex, DUPLEX),
];

fn field_getter(member: Member) -> Option<&'static str> {
    FIELD_GETTERS
        .iter()
        .find(|(entry, _)| *entry == member)
        .map(|(_, name)| *name)
}

/// The `referrer` getter: `no-referrer` reads as the empty string.
fn referrer(c: &mut Context<'_>, state: RootId) -> Outcome {
    let value = get(c, state, REFERRER)?;
    Ok(value)
}

/// The getters that read the request's own state rather than a stored field.
fn state_member(c: &mut Context<'_>, this: RootId, member: Member) -> Outcome {
    match member {
        Member::Destination => {
            slots(c, this)?;
            Ok(c.string_rooted(""))
        }
        Member::Referrer => {
            let state = slots(c, this)?;
            referrer(c, state)
        }
        Member::IsReloadNavigation | Member::IsHistoryNavigation => {
            slots(c, this)?;
            Ok(c.boolean(false))
        }
        Member::Body => {
            let state = slots(c, this)?;
            let body = get(c, state, BODY)?;
            if is_nullish(c, body) {
                return Ok(c.null());
            }
            get(c, body, body::field::STREAM)
        }
        Member::BodyUsed => {
            let state = slots(c, this)?;
            let body = get(c, state, BODY)?;
            let used = body::used(c, body)?;
            Ok(c.boolean(used))
        }
        Member::Construct
        | Member::Method
        | Member::Url
        | Member::Headers
        | Member::ReferrerPolicy
        | Member::Mode
        | Member::Credentials
        | Member::Cache
        | Member::Redirect
        | Member::Integrity
        | Member::Keepalive
        | Member::Signal
        | Member::Duplex
        | Member::Clone
        | Member::Blob
        | Member::ArrayBuffer
        | Member::Text
        | Member::Json
        | Member::FormData
        | Member::Bytes
        | Member::Inspect
        | Member::FollowAbort => Ok(c.undefined()),
    }
}

fn construct_member(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    crate::modules::util_shared_vm::require_new(c, "Request", None)?;
    required(c, args, 1, "Request constructor")?;
    let (input, init) = (arg(c, args, 0), arg(c, args, 1));
    construct(c, this, input, init)?;
    Ok(c.undefined())
}

fn inspect(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let state = slots(c, this)?;
    let mut fields = Vec::new();
    for entry in &MEMBERS[..INSPECTED_GETTERS] {
        let ClassMember::Getter(name, member) = *entry else {
            continue;
        };
        let value = match member {
            Member::Destination => c.string_rooted(""),
            Member::IsReloadNavigation | Member::IsHistoryNavigation => c.boolean(false),
            Member::Referrer => referrer(c, state)?,
            Member::Construct
            | Member::Method
            | Member::Url
            | Member::Headers
            | Member::ReferrerPolicy
            | Member::Mode
            | Member::Credentials
            | Member::Cache
            | Member::Redirect
            | Member::Integrity
            | Member::Keepalive
            | Member::Signal
            | Member::Body
            | Member::BodyUsed
            | Member::Duplex
            | Member::Clone
            | Member::Blob
            | Member::ArrayBuffer
            | Member::Text
            | Member::Json
            | Member::FormData
            | Member::Bytes
            | Member::Inspect
            | Member::FollowAbort => get(c, state, field_getter(member).unwrap_or(name))?,
        };
        fields.push((name, value));
    }
    let data = super::literal_fields(c, &fields)?;
    custom_inspect(c, this, "Request", data, args)
}

/// The abort listener of a dependent signal: it aborts the signal with the parent's reason.
fn follow_abort(c: &mut Context<'_>) -> Outcome {
    let [signal, parent] = captured(c)?;
    let reason = get(c, parent, "reason")?;
    crate::modules::abort_controller_shared_vm::abort(c, signal, reason)?;
    Ok(c.undefined())
}

/// The members that are not body readers: construction, state getters, clone, inspection and the
/// abort follower.
fn object_member(c: &mut Context<'_>, this: RootId, args: &[RootId], member: Member) -> Outcome {
    match member {
        Member::Construct => construct_member(c, this, args),
        Member::Destination
        | Member::Referrer
        | Member::IsReloadNavigation
        | Member::IsHistoryNavigation
        | Member::Body
        | Member::BodyUsed => state_member(c, this, member),
        Member::Clone => clone(c, this),
        Member::Inspect => inspect(c, this, args),
        Member::FollowAbort => follow_abort(c),
        Member::Method
        | Member::Url
        | Member::Headers
        | Member::ReferrerPolicy
        | Member::Mode
        | Member::Credentials
        | Member::Cache
        | Member::Redirect
        | Member::Integrity
        | Member::Keepalive
        | Member::Signal
        | Member::Duplex
        | Member::Blob
        | Member::ArrayBuffer
        | Member::Text
        | Member::Json
        | Member::FormData
        | Member::Bytes => Ok(c.undefined()),
    }
}

pub(crate) fn member(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let member: Member = current(c)?;
    if let Some(name) = field_getter(member) {
        let state = slots(c, this)?;
        return get(c, state, name);
    }
    match member {
        Member::Blob => consume(c, this, Consume::Blob),
        Member::ArrayBuffer => consume(c, this, Consume::ArrayBuffer),
        Member::Text => consume(c, this, Consume::Text),
        Member::Json => consume(c, this, Consume::Json),
        Member::FormData => consume(c, this, Consume::FormData),
        Member::Bytes => consume(c, this, Consume::Bytes),
        Member::Construct
        | Member::Method
        | Member::Url
        | Member::Headers
        | Member::Destination
        | Member::Referrer
        | Member::ReferrerPolicy
        | Member::Mode
        | Member::Credentials
        | Member::Cache
        | Member::Redirect
        | Member::Integrity
        | Member::Keepalive
        | Member::IsReloadNavigation
        | Member::IsHistoryNavigation
        | Member::Signal
        | Member::Body
        | Member::BodyUsed
        | Member::Duplex
        | Member::Clone
        | Member::Inspect
        | Member::FollowAbort => object_member(c, this, args, member),
    }
}
