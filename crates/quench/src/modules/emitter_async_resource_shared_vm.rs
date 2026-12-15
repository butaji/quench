//! `events.EventEmitterAsyncResource`: an EventEmitter whose emits run in the scope of its own
//! `AsyncResource`, an `EventEmitterReferencingAsyncResource` that names it back.
use super::event_target_shared_vm::{
    Accessor, AccessorName, Attrs, DataValue, Key, Member, Method, MethodData, install_members,
};
use super::event_target_shared_vm::{api, attach_slot, receiver_slot, require_new};
use crate::host::shared_vm::{MarkedOperation, marked_operation};
use crate::modules::js::{arg, get, is_nullish, put, Context};
use quench_runtime::{RootId, RootedError};

/// The event group's members naming the private slots: an emitter's resource, a resource's
/// emitter.
pub(super) const RESOURCE_SLOT: &str = "asyncEmitterResourceSlot";
pub(super) const EMITTER_SLOT: &str = "asyncResourceEmitterSlot";
const CLASS: &str = "EventEmitterAsyncResource";
const REFERENCING_CLASS: &str = "EventEmitterReferencingAsyncResource";

/// The methods of the class, named by their keys.
const METHODS: [Member; 2] = [
    Member::Method(Method::named(
        "emit",
        marked_operation!("emitterAsyncEmit"),
        MethodData::Plain,
    )),
    Member::Method(Method::named(
        "emitDestroy",
        marked_operation!("emitterAsyncDestroy"),
        MethodData::Plain,
    )),
];

/// A getter-only accessor named `get name`, as the class's accessors are.
const fn getter_only(name: &'static str, getter: MarkedOperation) -> Member {
    Member::Accessor(Accessor {
        key: Key::Name(name),
        getter,
        setter: None,
        getter_data: MethodData::Plain,
        setter_data: MethodData::Plain,
        naming: AccessorName::Keyed,
    })
}

/// The getters of the class's own accessors.
const ACCESSORS: [Member; 3] = [
    getter_only("asyncId", marked_operation!("emitterAsyncId")),
    getter_only("triggerAsyncId", marked_operation!("emitterAsyncTriggerId")),
    getter_only("asyncResource", marked_operation!("emitterAsyncResource")),
];

/// The referencing class's `eventEmitter` getter.
const EVENT_EMITTER: Member = getter_only("eventEmitter", marked_operation!("emitterAsyncEventEmitter"));

/// `EventEmitter.EventEmitterAsyncResource`, a getter that builds the class on first use.
pub(super) fn install(c: &mut Context<'_>, emitter: RootId) -> Result<(), RootedError> {
    let class_getter = Member::Accessor(Accessor {
        key: Key::Name(CLASS),
        getter: crate::host::shared_vm::marked_operation!("emitterAsyncConstructor"),
        setter: None,
        getter_data: MethodData::Plain,
        setter_data: MethodData::Plain,
        naming: AccessorName::Exact("get EventEmitterAsyncResource"),
    });
    install_members(c, emitter, &[class_getter], Attrs::ENUMERABLE, &[])?;
    Ok(())
}

/// A subclass constructor of `base` with a read-only `prototype`.
fn subclass(
    c: &mut Context<'_>,
    name: &str,
    operation: quench_runtime::HostFunctionId,
    base: RootId,
) -> Result<(RootId, RootId), RootedError> {
    let class = c.host_constructor_named(operation, name)?;
    c.set_prototype_rooted(class, base)?;
    let prototype = get(c, class, "prototype")?;
    let base_prototype = get(c, base, "prototype")?;
    c.set_prototype_rooted(prototype, base_prototype)?;
    install_members(
        c,
        class,
        &[Member::Data(Key::Name("prototype"), DataValue::Capture(0))],
        Attrs::of(&[]),
        &[prototype],
    )?;
    Ok((class, prototype))
}

/// The getter: the class, built once.
pub(crate) fn constructor(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let data = api(c)?;
    let cached = get(c, data, "asyncEmitterClass")?;
    if c.is_callable_rooted(cached)? {
        return Ok(cached);
    }
    define_referencing_class(c, data)?;
    let emitter = get(c, data, "emitter")?;
    let (class, prototype) = subclass(
        c,
        CLASS,
        crate::host::shared_vm::operation!("emitterAsyncResourceConstructor"),
        emitter,
    )?;
    install_members(c, prototype, &METHODS, Attrs::HIDDEN, &[])?;
    install_members(c, prototype, &ACCESSORS, Attrs::CONFIGURABLE, &[])?;
    put(c, data, "asyncEmitterClass", class)?;
    Ok(class)
}

/// Builds `EventEmitterReferencingAsyncResource` over `AsyncResource` and records it on `data`.
fn define_referencing_class(c: &mut Context<'_>, data: RootId) -> Result<(), RootedError> {
    let hooks = super::async_hooks_shared_vm::module(c)?;
    let resource = get(c, hooks, "AsyncResource")?;
    let (referencing, prototype) = subclass(
        c,
        REFERENCING_CLASS,
        crate::host::shared_vm::operation!("emitterAsyncReferencingConstructor"),
        resource,
    )?;
    install_members(c, prototype, &[EVENT_EMITTER], Attrs::CONFIGURABLE, &[])?;
    put(c, data, "asyncReferencingClass", referencing)
}

/// The resource options and name of `new EventEmitterAsyncResource(options)`: a string names the
/// resource; otherwise `options.name` does (required of the class itself), else the subclass's name.
fn resource_options_and_name(
    c: &mut Context<'_>,
    options: RootId,
) -> Result<(RootId, RootId), RootedError> {
    if c.string_text(options)?.is_some() {
        return Ok((c.undefined(), options));
    }
    let name = if is_nullish(c, options) {
        c.undefined()
    } else {
        get(c, options, "name")?
    };
    let data = api(c)?;
    let class = get(c, data, "asyncEmitterClass")?;
    let target = c.new_target_rooted().unwrap_or(class);
    if c.strict_equal_rooted(target, class)? && c.string_text(name)?.is_none() {
        return Err(super::util_shared_vm::argument_type_error(
            c,
            name,
            "options.name",
            "string",
        )?);
    }
    let name = if c.truthy_rooted(name)? {
        name
    } else {
        get(c, target, "name")?
    };
    Ok((options, name))
}

/// `new EventEmitterAsyncResource(options)`: the resource's options and name, then the emitter
/// constructor run on the receiver and the referencing resource attached to it.
pub(crate) fn initialize(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::util_shared_vm::require_new(c, CLASS, None)?;
    let options = arg(c, args, 0);
    let (options, name) = resource_options_and_name(c, options)?;
    let data = api(c)?;
    let emitter = get(c, data, "emitter")?;
    c.call_rooted(emitter, receiver, &[options])?;
    let referencing = get(c, data, "asyncReferencingClass")?;
    let resource = c.construct_rooted(referencing, referencing, &[receiver, name, options])?;
    attach_slot(c, receiver, RESOURCE_SLOT, resource)?;
    Ok(c.undefined())
}

/// `new EventEmitterReferencingAsyncResource(emitter, type, options)`.
pub(crate) fn initialize_referencing(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let emitter = arg(c, args, 0);
    super::async_hooks_module_shared_vm::resource_constructor(
        c,
        receiver,
        args.get(1..).unwrap_or_default(),
    )?;
    attach_slot(c, receiver, EMITTER_SLOT, emitter)?;
    Ok(c.undefined())
}

fn resource(c: &mut Context<'_>, receiver: RootId) -> Result<RootId, RootedError> {
    receiver_slot(c, receiver, RESOURCE_SLOT, CLASS)
}

/// `emit(event, ...args)`: `EventEmitter.prototype.emit` in the resource's scope.
pub(crate) fn emit(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let resource = resource(c, receiver)?;
    let data = api(c)?;
    let emitter = get(c, data, "emitter")?;
    let prototype = get(c, emitter, "prototype")?;
    let super_emit = get(c, prototype, "emit")?;
    let mut call = vec![super_emit, receiver];
    call.extend_from_slice(args);
    super::async_hooks_module_shared_vm::run_in_async_scope(c, resource, &call)
}

pub(crate) fn destroy(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let resource = resource(c, receiver)?;
    super::async_hooks_module_shared_vm::resource_destroy(c, resource, &[])?;
    Ok(c.undefined())
}

pub(crate) fn async_id(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let resource = resource(c, receiver)?;
    super::async_hooks_module_shared_vm::resource_async_id(c, resource, &[])
}

pub(crate) fn trigger_async_id(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let resource = resource(c, receiver)?;
    super::async_hooks_module_shared_vm::resource_trigger_async_id(c, resource, &[])
}

pub(crate) fn async_resource(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    resource(c, receiver)
}

pub(crate) fn event_emitter(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    receiver_slot(c, receiver, EMITTER_SLOT, REFERENCING_CLASS)
}
