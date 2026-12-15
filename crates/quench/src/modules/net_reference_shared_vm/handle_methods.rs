//! Native methods that net endpoint handles expose to JavaScript.
use super::*;
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};
use quench_runtime::HostFunctionId;

/// Defines a native method named `name` on `handle`, routed to `operation` with `data`.
pub(super) fn define_method(
    context: &mut NativeContext<'_>,
    handle: RootId,
    data: RootId,
    name: &str,
    operation: HostFunctionId,
) -> Result<(), RootedError> {
    let method = context.host_function_with_data(operation, data)?;
    let key = context.string_rooted("name");
    let name_root = context.string_rooted(name);
    install_members(
        context,
        method,
        &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::CONFIGURABLE,
        &[name_root],
    )?;
    set(context, handle, name, method)
}

/// Keep ref/unref inherited from TCPWrap's native prototype. Defining
/// endpoint-specific own methods here bypasses prototype overrides used by
/// Node internals and by applications instrumenting TCPWrap. The native
/// methods resolve the stable handle identity and route to the same
/// transport reference state for native and public net.Socket endpoints.
pub(super) fn install_has_ref(
    context: &mut NativeContext<'_>,
    handle: RootId,
    data: RootId,
) -> Result<(), RootedError> {
    define_method(
        context,
        handle,
        data,
        "hasRef",
        crate::host::shared_vm::operation!("netListenerHasRef"),
    )
}

/// Socket handles get TCP option methods for TCP endpoints, then the stream methods.
pub(super) fn install_socket_methods(
    context: &mut NativeContext<'_>,
    handle: RootId,
    data: RootId,
    id: u64,
) -> Result<(), RootedError> {
    if crate::modules::net_shared_vm::socket_is_tcp(&node_state(context).borrow().tcp, id) {
        install_tcp_option_methods(context, handle, data)?;
    }
    install_stream_methods(context, handle, data)
}

fn install_tcp_option_methods(
    context: &mut NativeContext<'_>,
    handle: RootId,
    data: RootId,
) -> Result<(), RootedError> {
    for (name, operation) in [
        (
            "setNoDelay",
            crate::host::shared_vm::operation!("netHandleSetNoDelay"),
        ),
        (
            "setKeepAlive",
            crate::host::shared_vm::operation!("netHandleSetKeepAlive"),
        ),
        (
            "setTypeOfService",
            crate::host::shared_vm::operation!("netHandleSetTypeOfService"),
        ),
        (
            "getTypeOfService",
            crate::host::shared_vm::operation!("netHandleGetTypeOfService"),
        ),
        (
            "getsockname",
            crate::host::shared_vm::operation!("netHandleGetSockName"),
        ),
        (
            "getpeername",
            crate::host::shared_vm::operation!("netHandleGetPeerName"),
        ),
    ] {
        define_method(context, handle, data, name, operation)?;
    }
    Ok(())
}

fn install_stream_methods(
    context: &mut NativeContext<'_>,
    handle: RootId,
    data: RootId,
) -> Result<(), RootedError> {
    for (name, operation) in [
        (
            "readStart",
            crate::host::shared_vm::operation!("netHandleReadStart"),
        ),
        (
            "readStop",
            crate::host::shared_vm::operation!("netHandleReadStop"),
        ),
        (
            "hasPendingRead",
            crate::host::shared_vm::operation!("netHandleHasPendingRead"),
        ),
    ] {
        define_method(context, handle, data, name, operation)?;
    }
    define_method(
        context,
        handle,
        data,
        "close",
        crate::host::shared_vm::operation!("netHandleClose"),
    )
}
