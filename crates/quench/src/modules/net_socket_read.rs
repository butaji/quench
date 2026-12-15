//! Socket pull requests and native read interest retain the original handle hooks.
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};
use crate::modules::js::call_method;
use crate::modules::js::{get, set};
use crate::modules::node_errors_shared_vm::{plain_text_coded, Plain};
use quench_runtime::{NativeContext, RootId, RootedError};

fn read_error(
    context: &mut NativeContext<'_>,
    socket: RootId,
    status: RootId,
) -> Result<(), RootedError> {
    let status_number = context.to_number(status)?;
    let text = super::util_system_error_shared_vm::system_error_name(status_number);
    let error = plain_text_coded(context, Plain::Error, &text, &format!("read {text}"))?;
    set(context, error, "errno", status)?;
    let syscall = context.string_rooted("read");
    set(context, error, "syscall", syscall)?;
    call_method(context, socket, "destroy", &[error])?;
    Ok(())
}

pub(crate) fn read(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let socket = args[0];
    let connecting = get(context, socket, "connecting")?;
    let pending_tls = super::tls_shared_vm::sessions::find_owner(context, socket)?.is_some()
        && super::tls_shared_vm::socket::physical_owner(context, socket)?.is_none();
    let waiting = if context.truthy_rooted(connecting)? || pending_tls {
        true
    } else {
        let handle = get(context, socket, "_handle")?;
        !context.truthy_rooted(handle)?
    };
    if waiting {
        let data = context.array_rooted(args)?;
        let callback = context.host_function_with_data(
            crate::host::shared_vm::operation!("netSocketReadAfterConnect"),
            data,
        )?;
        let connect = context.string_rooted("connect");
        call_method(context, socket, "once", &[connect, callback])?;
    } else {
        let handle = get(context, socket, "_handle")?;
        let reading = get(context, handle, "reading")?;
        if !context.truthy_rooted(reading)? {
            let handle = get(context, socket, "_handle")?;
            let yes = context.boolean(true);
            set(context, handle, "reading", yes)?;
            let handle = get(context, socket, "_handle")?;
            let status = call_method(context, handle, "readStart", &[])?;
            if context.truthy_rooted(status)? {
                read_error(context, socket, status)?;
            }
        }
    }
    Ok(context.undefined())
}
pub(crate) fn read_after_connect(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let data = context.host_function_data()?;
    let socket = get(context, data, "0")?;
    let amount = get(context, data, "1")?;
    call_method(context, socket, "_read", &[amount])
}
pub(crate) fn initialize(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let socket = args[0];
    let handle = get(context, socket, "_handle")?;
    if context.truthy_rooted(handle)? {
        let paused = get(context, args[1], "pauseOnCreate")?;
        if context.truthy_rooted(paused)? {
            let handle = get(context, socket, "_handle")?;
            let no = context.boolean(false);
            set(context, handle, "reading", no)?;
            let handle = get(context, socket, "_handle")?;
            call_method(context, handle, "readStop", &[])?;
            set(context, socket, "readableFlowing", no)?;
        } else {
            let manual = get(context, args[1], "manualStart")?;
            if !context.truthy_rooted(manual)? {
                let zero = context.number(0.0);
                call_method(context, socket, "read", &[zero])?;
            }
        }
    }
    Ok(context.undefined())
}

pub(crate) fn connected(
    context: &mut NativeContext<'_>,
    socket: RootId,
) -> Result<(), RootedError> {
    let ready = context.string_rooted("ready");
    call_method(context, socket, "emit", &[ready])?;
    let readable = get(context, socket, "readable")?;
    if context.truthy_rooted(readable)? {
        let paused = call_method(context, socket, "isPaused", &[])?;
        if !context.truthy_rooted(paused)? {
            let zero = context.number(0.0);
            call_method(context, socket, "read", &[zero])?;
        }
    }
    Ok(())
}

pub(crate) fn delivered(
    context: &mut NativeContext<'_>,
    socket: RootId,
    result: RootId,
) -> Result<(), RootedError> {
    if !context.truthy_rooted(result)? {
        let handle = get(context, socket, "_handle")?;
        if !context.truthy_rooted(handle)? {
            return Ok(());
        }
        let no = context.boolean(false);
        set(context, handle, "reading", no)?;
        let destroyed = get(context, socket, "destroyed")?;
        if !context.truthy_rooted(destroyed)? {
            let status = call_method(context, handle, "readStop", &[])?;
            if context.truthy_rooted(status)? {
                read_error(context, socket, status)?;
            }
        }
    }
    Ok(())
}

/// TLS owns one mutable reading view; its original TCP handle forwards to it.
pub(crate) fn redirect_parent_reading(
    context: &mut NativeContext<'_>,
    parent: RootId,
    handle: RootId,
) -> Result<(), RootedError> {
    let getter = context.host_function_with_data(
        crate::host::shared_vm::operation!("netParentReadingGet"),
        handle,
    )?;
    let setter = context.host_function_with_data(
        crate::host::shared_vm::operation!("netParentReadingSet"),
        handle,
    )?;
    let name = context.string_rooted("name");
    let value = context.string_rooted("get");
    install_members(
        context,
        getter,
        &[Member::Data(Key::Rooted(name), DataValue::Capture(0))],
        Attrs::CONFIGURABLE,
        &[value],
    )?;
    let value = context.string_rooted("set");
    install_members(
        context,
        setter,
        &[Member::Data(Key::Rooted(name), DataValue::Capture(0))],
        Attrs::CONFIGURABLE,
        &[value],
    )?;
    let descriptor = context.null_object_rooted()?;
    set(context, descriptor, "get", getter)?;
    set(context, descriptor, "set", setter)?;
    let key = context.string_rooted("reading");
    context.define_property_descriptor_rooted(parent, key, descriptor)?;
    Ok(())
}
pub(crate) fn parent_reading_get(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let handle = context.host_function_data()?;
    get(context, handle, "reading")
}
pub(crate) fn parent_reading_set(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let handle = context.host_function_data()?;
    set(context, handle, "reading", args[0])?;
    Ok(context.undefined())
}
