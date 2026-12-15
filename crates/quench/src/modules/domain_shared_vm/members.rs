//! `node:domain` domain objects: construction, entering and exiting, membership, and the
//! `run`, `bind` and `intercept` wrappers that run callbacks inside a domain.
use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use super::*;

/// `new Domain()`.
pub(crate) fn construct(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::util_shared_vm::require_new(c, "Domain", None)?;
    let state = state(c)?;
    let emitter = crate::host::shared_vm::commonjs::events_module(c)?;
    let init = get(c, emitter, "init")?;
    c.call_rooted(init, this, &[])?;
    let members = c.array_rooted(&[])?;
    put(c, this, "members", members)?;
    let hook = get(c, state, STATE_HOOK)?;
    call_method(c, hook, "enable", &[])?;
    let update = get(c, state, STATE_UPDATE)?;
    for event in ["removeListener", "newListener"] {
        let event = c.string_rooted(event);
        call_method(c, this, "on", &[event, update])?;
    }
    Ok(c.undefined())
}

pub(crate) fn create(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
    let state = state(c)?;
    let class = get(c, state, STATE_CLASS)?;
    c.construct_rooted(class, class, &[])
}

pub(crate) fn enter_method(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let state = state(c)?;
    enter(c, state, this)?;
    Ok(c.undefined())
}

pub(crate) fn exit_method(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let state = state(c)?;
    exit(c, state, this)?;
    Ok(c.undefined())
}

/// `domain.add(emitter)`: the emitter (or timer) joins this domain, leaving its previous
/// one; a domain does not join a domain it is (transitively) a member of.
pub(crate) fn add(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let state = state(c)?;
    let undefined = c.undefined();
    let member = arg(c, args, 0);
    let current = get(c, member, DOMAIN)?;
    if c.strict_equal_rooted(current, this)? {
        return Ok(undefined);
    }
    if c.truthy_rooted(current)? {
        call_method(c, current, "remove", &[member])?;
    }
    let mut parent = get(c, this, DOMAIN)?;
    if c.truthy_rooted(parent)? && is_domain(c, state, member)? {
        while c.truthy_rooted(parent)? {
            if c.strict_equal_rooted(parent, member)? {
                return Ok(undefined);
            }
            parent = get(c, parent, DOMAIN)?;
        }
    }
    install_members(
        c,
        member,
        &[
            Member::Data(Key::Name(DOMAIN), DataValue::Capture(0)),
        ],
        Attrs::HIDDEN,
        &[this],
    )?;
    let members = get(c, this, "members")?;
    call_method(c, members, "push", &[member])?;
    Ok(undefined)
}

pub(crate) fn remove(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let member = arg(c, args, 0);
    let null = c.null();
    put(c, member, DOMAIN, null)?;
    let members = get(c, this, "members")?;
    let index = call_method(c, members, "indexOf", &[member])?;
    if c.to_number(index)? >= 0.0 {
        let one = c.number(1.0);
        call_method(c, members, "splice", &[index, one])?;
    }
    Ok(c.undefined())
}

/// `domain.run(fn, ...args)`: `fn.apply(domain, args)` inside the domain.
pub(crate) fn run(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let callback = arg(c, args, 0);
    call_method(c, this, "enter", &[])?;
    let result = c.call_rooted(callback, this, args.get(1..).unwrap_or(&[]))?;
    call_method(c, this, "exit", &[])?;
    Ok(result)
}

/// The wrapper `bind` and `intercept` return, with its domain and callback.
fn wrapper(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
    operation: quench_runtime::HostFunctionId,
    name: &str,
) -> Result<RootId, RootedError> {
    let callback = arg(c, args, 0);
    let data = c.array_rooted(&[this, callback])?;
    c.host_function_named_with_data(operation, name, data)
}

fn wrapped(c: &mut Context<'_>) -> Result<(RootId, RootId), RootedError> {
    let data = c.host_function_data()?;
    Ok((get(c, data, "0")?, get(c, data, "1")?))
}

/// `callback.apply(receiver, args)` inside `domain`.
pub(super) fn run_in(
    c: &mut Context<'_>,
    domain: RootId,
    callback: RootId,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    call_method(c, domain, "enter", &[])?;
    let result = c.call_rooted(callback, receiver, args)?;
    call_method(c, domain, "exit", &[])?;
    Ok(result)
}

pub(crate) fn bind(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let bound = wrapper(
        c,
        this,
        args,
        crate::host::shared_vm::operation!("domainRunBound"),
        "runBound",
    )?;
    install_members(
        c,
        bound,
        &[
            Member::Data(Key::Name(DOMAIN), DataValue::Capture(0)),
        ],
        Attrs::HIDDEN,
        &[this],
    )?;
    Ok(bound)
}

pub(crate) fn run_bound(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let (domain, callback) = wrapped(c)?;
    run_in(c, domain, callback, this, args)
}

pub(crate) fn intercept(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    wrapper(
        c,
        this,
        args,
        crate::host::shared_vm::operation!("domainRunIntercepted"),
        "runIntercepted",
    )
}

/// An intercepted callback: an `Error` first argument goes to the domain's `'error'`
/// listeners; otherwise the callback runs inside the domain without it.
pub(crate) fn run_intercepted(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let (domain, callback) = wrapped(c)?;
    let first = arg(c, args, 0);
    let error_class = c.with_startup_intrinsics(|c| {
        let global = c.global_root()?;
        get(c, global, "Error")
    })?;
    if c.truthy_rooted(first)?
        && c.is_object_rooted(first)?
        && c.instance_of_rooted(first, error_class)?
    {
        put(c, first, "domainBound", callback)?;
        let no = c.boolean(false);
        put(c, first, "domainThrown", no)?;
        install_members(
            c,
            first,
            &[
                Member::Data(Key::Name(DOMAIN), DataValue::Capture(0)),
            ],
            Attrs::HIDDEN,
            &[domain],
        )?;
        let event = c.string_rooted(ERROR_EVENT);
        call_method(c, domain, "emit", &[event, first])?;
        return Ok(c.undefined());
    }
    run_in(c, domain, callback, this, args.get(1..).unwrap_or(&[]))
}
