//! `node:domain` async resources and native callbacks: the pairing of resources with the domain
//! they were made in, and the top-level callback that runs a receiver's callback in its domain.
use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use super::members::run_in;
use super::*;

/// The argument of `init` that carries the async resource itself.
const RESOURCE_ARGUMENT: usize = 3;
const PROMISE_RESOURCE: &str = "PROMISE";
const MAKE_CALLBACK_DEPRECATION: (&str, &str) = (
    "Using a domain property in MakeCallback is deprecated. Use the async_context variant of MakeCallback or the AsyncResource class instead.",
    "DEP0097",
);

/// The pairing of async resources with the domain they were made in.
fn pairing(c: &mut Context<'_>, member: &str, args: &[RootId]) -> Result<RootId, RootedError> {
    let state = state(c)?;
    let pairing = get(c, state, STATE_PAIRING)?;
    let method = intrinsic(c, "Map", member)?;
    c.call_rooted(method, pairing, args)
}

/// Whether a `PROMISE` resource is from another realm (a vm context): such a promise gets no
/// `domain` to escape through.
fn is_foreign_promise(
    c: &mut Context<'_>,
    kind: RootId,
    resource: RootId,
) -> Result<bool, RootedError> {
    let promise = c.with_startup_intrinsics(|c| {
        let global = c.global_root()?;
        get(c, global, "Promise")
    })?;
    Ok(c.string_text(kind)?.as_deref() == Some(PROMISE_RESOURCE)
        && !(c.is_object_rooted(resource)? && c.instance_of_rooted(resource, promise)?))
}

pub(crate) fn hook_init(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let undefined = c.undefined();
    let process = process(c)?;
    let domain = get(c, process, DOMAIN)?;
    if nullish(c, domain) {
        return Ok(undefined);
    }
    let (id, kind, resource) = (
        arg(c, args, 0),
        arg(c, args, 1),
        arg(c, args, RESOURCE_ARGUMENT),
    );
    pairing(c, "set", &[id, domain])?;
    if !is_foreign_promise(c, kind, resource)? && c.is_object_rooted(resource)? {
        install_members(
            c,
            resource,
            &[
                Member::Data(Key::Name(DOMAIN), DataValue::Capture(0)),
            ],
            Attrs::HIDDEN,
            &[domain],
        )?;
    }
    Ok(undefined)
}

fn paired_domain(c: &mut Context<'_>, args: &[RootId]) -> Result<Option<RootId>, RootedError> {
    let id = arg(c, args, 0);
    let domain = pairing(c, "get", &[id])?;
    Ok((!c
        .rooted_value(domain)
        .is_some_and(|value| value.is_undefined()))
    .then_some(domain))
}

pub(crate) fn hook_before(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    if let Some(domain) = paired_domain(c, args)? {
        call_method(c, domain, "enter", &[])?;
    }
    Ok(c.undefined())
}

pub(crate) fn hook_after(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    if let Some(domain) = paired_domain(c, args)? {
        call_method(c, domain, "exit", &[])?;
    }
    Ok(c.undefined())
}

pub(crate) fn hook_destroy(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let id = arg(c, args, 0);
    pairing(c, "delete", &[id])?;
    Ok(c.undefined())
}

/// The domain on `this` when the receiver is an object, else `undefined`.
fn receiver_domain(c: &mut Context<'_>, this: RootId) -> Result<RootId, RootedError> {
    if c.is_object_rooted(this)? {
        get(c, this, DOMAIN)
    } else {
        Ok(c.undefined())
    }
}

/// Whether the make-callback deprecation is due: a domain is active and it was not warned yet.
fn deprecation_due(c: &mut Context<'_>, state: RootId) -> Result<bool, RootedError> {
    let exports = get(c, state, STATE_EXPORTS)?;
    let active = get(c, exports, ACTIVE)?;
    let warned = get(c, state, STATE_DEPRECATED)?;
    Ok(c.truthy_rooted(active)? && !c.truthy_rooted(warned)?)
}

/// The callback's name for the deprecation message, `anonymous` when it has none.
fn callee_name(c: &mut Context<'_>, callback: RootId) -> Result<String, RootedError> {
    let name = get(c, callback, "name")?;
    let name = c.to_string(name)?;
    Ok(if name.is_empty() {
        "anonymous".to_owned()
    } else {
        name
    })
}

/// Emits Node's make-callback deprecation once, naming the callback and its receiver.
fn warn_make_callback_deprecated(
    c: &mut Context<'_>,
    state: RootId,
    callback: RootId,
    this: RootId,
) -> Result<(), RootedError> {
    let yes = c.boolean(true);
    install_members(
        c,
        state,
        &[
            Member::Data(Key::Name(STATE_DEPRECATED), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[yes],
    )?;
    let method = callee_name(c, callback)?;
    let constructor = get(c, this, "constructor")?;
    let target = get(c, constructor, "name")?;
    let target = c.to_string(target)?;
    let message = c.string_rooted(&format!(
        "{} (Triggered by calling {method} on {target}.)",
        MAKE_CALLBACK_DEPRECATION.0
    ));
    let kind = c.string_rooted("DeprecationWarning");
    let code = c.string_rooted(MAKE_CALLBACK_DEPRECATION.1);
    let process = process(c)?;
    call_method(c, process, "emitWarning", &[message, kind, code])?;
    Ok(())
}

/// Node's `topLevelDomainCallback(cb, ...args)`, which native callbacks without an async
/// context run through: inside the receiver's domain, if it has one.
pub(crate) fn top_level_callback(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let state = state(c)?;
    let callback = arg(c, args, 0);
    let rest = args.get(1..).unwrap_or(&[]);
    let domain = receiver_domain(c, this)?;
    if !c.truthy_rooted(domain)? {
        return c.call_rooted(callback, this, rest);
    }
    if deprecation_due(c, state)? {
        warn_make_callback_deprecated(c, state, callback, this)?;
    }
    run_in(c, domain, callback, this, rest)
}
