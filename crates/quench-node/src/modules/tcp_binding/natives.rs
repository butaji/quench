//! The native TCP prototypes: the methods each one defines, and the accessors they carry.

use super::*;
use crate::host::shared_vm::{marked_operation, operation};
use crate::modules::event_target_shared_vm::{Attr, Attrs, Key};
use crate::modules::host_members::define_value;
use crate::modules::js::{accessor, get};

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
        marked_operation!("nativeStreamConnect"),
    ),
    (
        NativeOwner::Tcp,
        "connect6",
        marked_operation!("nativeStreamConnect6"),
    ),
    (
        NativeOwner::Libuv,
        "shutdown",
        marked_operation!("nativeStreamShutdown"),
    ),
    (
        NativeOwner::Libuv,
        "writeBuffer",
        marked_operation!("nativeStreamWriteBuffer"),
    ),
    (
        NativeOwner::Libuv,
        "readStart",
        marked_operation!("nativeStreamReadStart"),
    ),
    (
        NativeOwner::Libuv,
        "readStop",
        marked_operation!("nativeStreamReadStop"),
    ),
    (NativeOwner::Tcp, "bind", marked_operation!("nativeTcpBind")),
    (
        NativeOwner::Tcp,
        "bind6",
        marked_operation!("nativeTcpBind6"),
    ),
    (
        NativeOwner::Tcp,
        "listen",
        marked_operation!("nativeTcpListen"),
    ),
    (
        NativeOwner::Tcp,
        "getsockname",
        marked_operation!("nativeTcpName"),
    ),
    (
        NativeOwner::Handle,
        "close",
        marked_operation!("nativeTcpClose"),
    ),
    (
        NativeOwner::Handle,
        "ref",
        marked_operation!("nativeTcpRef"),
    ),
    (
        NativeOwner::Handle,
        "unref",
        marked_operation!("nativeTcpUnref"),
    ),
    (
        NativeOwner::Handle,
        "hasRef",
        marked_operation!("nativeTcpHasRef"),
    ),
];

/// The TCP, LibuvStreamWrap and HandleWrap prototypes, cached as the native templates' authorities
/// and linked into Node's prototype chain.
pub(super) fn native_prototypes(
    c: &mut Context<'_>,
    tcp: RootId,
) -> Result<(RootId, RootId, RootId), RootedError> {
    let tp = get(c, tcp, "prototype")?;
    let libuv =
        c.host_constructor_named(operation!("nativeAsyncWrapConstruct"), "LibuvStreamWrap")?;
    let lp = get(c, libuv, "prototype")?;
    let handle = c.host_constructor_named(operation!("nativeAsyncWrapConstruct"), "HandleWrap")?;
    let hp = get(c, handle, "prototype")?;
    crate::modules::js::memo(c, TCP_PROTOTYPE, |_| Ok(tp))?;
    crate::modules::js::memo(c, LIBUV_PROTOTYPE, |_| Ok(lp))?;
    crate::modules::js::memo(c, HANDLE_PROTOTYPE, |_| Ok(hp))?;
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
        define_value(c, target, name, f, Attrs::ENUMERABLE)?;
    }
    Ok(())
}

/// An enumerable getter-only accessor `key` on `target`, whose getter is the native `operation`.
fn define_native_getter(
    c: &mut Context<'_>,
    target: RootId,
    key: &'static str,
    operation: quench_runtime::HostFunctionId,
) -> Result<(), RootedError> {
    let getter = c.host_function(operation)?;
    accessor(
        c,
        target,
        Key::Name(key),
        getter,
        None,
        Attrs::of(&[Attr::Enumerable]),
    )
}
/// Defines the native methods on their prototypes, then the `fd` and `writeQueueSize` accessors.
pub(super) fn define_native_surface(
    c: &mut Context<'_>,
    tp: RootId,
    lp: RootId,
    hp: RootId,
) -> Result<(), RootedError> {
    define_native_methods(c, tp, lp, hp)?;
    define_native_getter(c, tp, "fd", operation!("nativeTcpFd"))?;
    define_native_getter(c, lp, "writeQueueSize", operation!("nativeTcpQueue"))
}
