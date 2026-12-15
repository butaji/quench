//! The native TCP prototypes: the methods each one defines, and the accessors they carry.

use super::*;
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};

/// The native prototype a method of the binding is defined on.
#[derive(Clone, Copy)]
enum NativeOwner {
    Tcp,
    Libuv,
    Handle,
}

/// The native methods in the order the binding defines them, each with its prototype.
const NATIVE_METHODS: &[(NativeOwner, &str, crate::host::shared_vm::MarkedOperation)] = &[
    (
        NativeOwner::Tcp,
        "connect",
        crate::host::shared_vm::marked_operation!("nativeStreamConnect"),
    ),
    (
        NativeOwner::Tcp,
        "connect6",
        crate::host::shared_vm::marked_operation!("nativeStreamConnect6"),
    ),
    (
        NativeOwner::Libuv,
        "shutdown",
        crate::host::shared_vm::marked_operation!("nativeStreamShutdown"),
    ),
    (
        NativeOwner::Libuv,
        "writeBuffer",
        crate::host::shared_vm::marked_operation!("nativeStreamWriteBuffer"),
    ),
    (
        NativeOwner::Libuv,
        "readStart",
        crate::host::shared_vm::marked_operation!("nativeStreamReadStart"),
    ),
    (
        NativeOwner::Libuv,
        "readStop",
        crate::host::shared_vm::marked_operation!("nativeStreamReadStop"),
    ),
    (
        NativeOwner::Tcp,
        "bind",
        crate::host::shared_vm::marked_operation!("nativeTcpBind"),
    ),
    (
        NativeOwner::Tcp,
        "bind6",
        crate::host::shared_vm::marked_operation!("nativeTcpBind6"),
    ),
    (
        NativeOwner::Tcp,
        "listen",
        crate::host::shared_vm::marked_operation!("nativeTcpListen"),
    ),
    (
        NativeOwner::Tcp,
        "getsockname",
        crate::host::shared_vm::marked_operation!("nativeTcpName"),
    ),
    (
        NativeOwner::Handle,
        "close",
        crate::host::shared_vm::marked_operation!("nativeTcpClose"),
    ),
    (
        NativeOwner::Handle,
        "ref",
        crate::host::shared_vm::marked_operation!("nativeTcpRef"),
    ),
    (
        NativeOwner::Handle,
        "unref",
        crate::host::shared_vm::marked_operation!("nativeTcpUnref"),
    ),
    (
        NativeOwner::Handle,
        "hasRef",
        crate::host::shared_vm::marked_operation!("nativeTcpHasRef"),
    ),
];

/// The TCP, LibuvStreamWrap and HandleWrap prototypes, cached as the native templates' authorities
/// and linked into Node's prototype chain.
pub(super) fn native_prototypes(
    c: &mut Context<'_>,
    tcp: RootId,
) -> Result<(RootId, RootId, RootId), RootedError> {
    let tp = get(c, tcp, "prototype")?;
    let libuv = c.host_constructor_named(
        crate::host::shared_vm::operation!("nativeAsyncWrapConstruct"),
        "LibuvStreamWrap",
    )?;
    let lp = get(c, libuv, "prototype")?;
    let handle = c.host_constructor_named(
        crate::host::shared_vm::operation!("nativeAsyncWrapConstruct"),
        "HandleWrap",
    )?;
    let hp = get(c, handle, "prototype")?;
    crate::host::shared_vm::commonjs::cached_native_binding(c, TCP_PROTOTYPE, |_| Ok(tp))?;
    crate::host::shared_vm::commonjs::cached_native_binding(c, LIBUV_PROTOTYPE, |_| Ok(lp))?;
    crate::host::shared_vm::commonjs::cached_native_binding(c, HANDLE_PROTOTYPE, |_| Ok(hp))?;
    c.set_prototype_rooted(tp, lp)?;
    c.set_prototype_rooted(lp, hp)?;
    let ap = crate::modules::native_async_wrap::prototype(c)?;
    c.set_prototype_rooted(hp, ap)?;
    Ok((tp, lp, hp))
}

/// Defines each native method on the prototype its table entry names.
fn define_native_methods(
    c: &mut Context<'_>,
    tcp: RootId,
    libuv: RootId,
    handle: RootId,
) -> Result<(), RootedError> {
    for &(owner, name, operation) in NATIVE_METHODS {
        let target = match owner {
            NativeOwner::Tcp => tcp,
            NativeOwner::Libuv => libuv,
            NativeOwner::Handle => handle,
        };
        let f = c.host_function_named(operation.id(), name)?;
        let install_key = c.string_rooted(name);
        install_members(
            c,
            target,
            &[Member::Data(
                Key::Rooted(install_key),
                DataValue::Capture(0),
            )],
            Attrs::ENUMERABLE,
            &[f],
        )?;
    }
    Ok(())
}

/// An enumerable getter-only accessor `key` on `target`, whose getter is the native `operation`.
fn define_native_getter(
    c: &mut Context<'_>,
    target: RootId,
    key: &str,
    operation: quench_runtime::HostFunctionId,
) -> Result<(), RootedError> {
    let getter = c.host_function(operation)?;
    let descriptor = c.null_object_rooted()?;
    install_members(
        c,
        descriptor,
        &[Member::Data(Key::Name("get"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[getter],
    )?;
    let yes = c.boolean(true);
    install_members(
        c,
        descriptor,
        &[Member::Data(Key::Name("enumerable"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[yes],
    )?;
    let key = c.string_rooted(key);
    c.define_property_descriptor_rooted(target, key, descriptor)?;
    Ok(())
}
/// Defines the native methods on their prototypes, then the `fd` and `writeQueueSize` accessors.
pub(super) fn define_native_surface(
    c: &mut Context<'_>,
    tp: RootId,
    lp: RootId,
    hp: RootId,
) -> Result<(), RootedError> {
    define_native_methods(c, tp, lp, hp)?;
    define_native_getter(
        c,
        tp,
        "fd",
        crate::host::shared_vm::operation!("nativeTcpFd"),
    )?;
    define_native_getter(
        c,
        lp,
        "writeQueueSize",
        crate::host::shared_vm::operation!("nativeTcpQueue"),
    )
}
