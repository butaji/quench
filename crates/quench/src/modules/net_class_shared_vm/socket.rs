//! `net.Socket`: the class and its construction, and the members that report or set the
//! socket's state, address and handle options.

use super::timers::{clear_timeout_timer, socket_reset_timeout};
use super::*;
use crate::host::shared_vm::marked_operation;
use crate::modules::event_target_shared_vm::{
    Attrs as TableAttrs, DataValue as TableDataValue, Key as TableKey, Member as TableMember,
    install_members,
};
use crate::modules::js::is_nullish;
use crate::modules::node_errors_shared_vm::{ErrorClass, build_coded};

const SOCKET_METHODS: &[Member] = &[
    table_method("_write", marked_operation!("netSocketWriteChunk")),
    table_method("_writev", marked_operation!("netSocketWriteChunks")),
    table_method("_final", marked_operation!("netSocketFinal")),
    table_method("_destroy", marked_operation!("netSocketDestroyHandle")),
    table_method("emit", marked_operation!("netSocketEmit")),
    table_method(
        "setEncoding",
        marked_operation!("netSocketSetEncodingMethod"),
    ),
    table_method("_unrefTimer", marked_operation!("netSocketUnrefTimer")),
    table_method("address", marked_operation!("netSocketAddress")),
    table_method("setTimeout", marked_operation!("netSocketSetTimeout")),
    table_method(
        "_quenchResetTimeout",
        marked_operation!("netSocketResetTimeout"),
    ),
    table_method("write", marked_operation!("netSocketWriteMethod")),
    table_method("end", marked_operation!("netSocketEndMethod")),
    table_method("connect", marked_operation!("netSocketConnectMethod")),
    table_method("ref", marked_operation!("netSocketRef")),
    table_method("unref", marked_operation!("netSocketUnref")),
    table_method(
        "setTypeOfService",
        marked_operation!("netSocketSetTypeOfService"),
    ),
    table_method(
        "getTypeOfService",
        marked_operation!("netSocketGetTypeOfService"),
    ),
    table_method(
        "resetAndDestroy",
        marked_operation!("netSocketResetAndDestroy"),
    ),
    table_method("_reset", marked_operation!("netSocketReset")),
];

/// The `Socket` class as the net table's member.
const EXPORTED_SOCKET: [Member; 1] = [Member::Data(Key::Name("Socket"), DataValue::Capture(0))];

/// The socket's own function members, each the transport operation it is named after.
const SOCKET_FUNCTIONS: &[Member] = &[
    Member::Data(Key::Name("_read"), DataValue::Capture(0)),
    Member::Data(Key::Name("setNoDelay"), DataValue::Capture(1)),
    Member::Data(Key::Name("setKeepAlive"), DataValue::Capture(2)),
];

const SOCKET_GETTERS: &[Member] = &[
    table_getter("readyState", marked_operation!("netSocketReadyState")),
    table_getter("bufferSize", marked_operation!("netSocketBufferSize")),
    table_getter(
        "writableLength",
        marked_operation!("netSocketWritableLength"),
    ),
    table_getter("pending", marked_operation!("netSocketPending")),
];

/// The Socket class on `table`: its constructor, prototype members and accessors.
pub(super) fn build_class(
    c: &mut Context<'_>,
    table: RootId,
    operations: &Operations,
) -> Result<RootId, RootedError> {
    let socket = c.host_constructor_named_with_data(
        crate::host::shared_vm::operation!("netSocketConstruct"),
        "Socket",
        table,
    )?;
    let prototype = get(c, socket, "prototype")?;
    let duplex_prototype = get(c, operations.duplex, "prototype")?;
    c.set_prototype_rooted(prototype, duplex_prototype)?;
    c.set_prototype_rooted(socket, operations.duplex)?;
    install_members(c, table, &EXPORTED_SOCKET, Attrs::of(&[]), &[socket])?;
    install_members(c, prototype, SOCKET_METHODS, Attrs::HIDDEN, &[table])?;
    install_members(
        c,
        prototype,
        SOCKET_FUNCTIONS,
        Attrs::HIDDEN,
        &[
            operations.read,
            operations.set_no_delay,
            operations.set_keep_alive,
        ],
    )?;
    install_members(c, prototype, SOCKET_GETTERS, Attrs::HIDDEN, &[table])?;
    Ok(socket)
}

/// `new net.Socket(options)`.
pub(crate) fn socket_construct(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    if let Some(socket) = construct_without_new(c, this, "Socket", args)? {
        return Ok(socket);
    }
    let given = arg(c, args, 0);
    let given = if is_undefined(c, given) {
        c.object_rooted()?
    } else {
        given
    };
    let no = c.boolean(false);
    let options = invoke(c, "socketOptions", &[given, no])?;
    let stream_options = duplex_options(c, options)?;
    let duplex = operation(c, "duplex")?;
    c.call_rooted(duplex, this, &[stream_options])?;
    let readable_end = operation(c, "readableEnd")?;
    invoke(c, "initEnd", &[this, options, readable_end])?;
    attach_handle(c, this, options)?;
    invoke(c, "initSocketOptions", &[this, options])?;
    put_bool(c, this, "connecting", false)?;
    reset_socket_state(c, this)?;
    invoke(c, "initializeRead", &[this, options])?;
    Ok(this)
}

/// The Duplex options of a socket: the transport's own stream members removed,
/// `autoDestroy` on and `emitClose` off.
fn duplex_options(c: &mut Context<'_>, options: RootId) -> Result<RootId, RootedError> {
    let stream_options = c.object_rooted()?;
    {
        let global = c.global_root()?;
        let object = get(c, global, "Object")?;
        call_method(c, object, "assign", &[stream_options, options])?;
    }
    let undefined = c.undefined();
    for name in ["read", "write", "writev", "final", "destroy", "construct"] {
        set(c, stream_options, name, undefined)?;
    }
    put_bool(c, stream_options, "autoDestroy", true)?;
    let half_open = get(c, options, "allowHalfOpen")?;
    if is_nullish(c, half_open) {
        put_bool(c, stream_options, "allowHalfOpen", false)?;
    }
    put_bool(c, stream_options, "emitClose", false)?;
    Ok(stream_options)
}

/// Adopt the `handle` option as the socket's native handle and record its async id.
fn attach_handle(c: &mut Context<'_>, this: RootId, options: RootId) -> Result<(), RootedError> {
    let handle = get(c, options, "handle")?;
    let handle = if c.truthy_rooted(handle)? {
        handle
    } else {
        c.null()
    };
    set(c, this, "_handle", handle)?;
    let async_id = if has_method(c, handle, "getAsyncId")? {
        call_method(c, handle, "getAsyncId", &[])?
    } else {
        c.number(-1.0)
    };
    let async_id_symbol = operation(c, "asyncId")?;
    c.set_property_rooted(this, async_id_symbol, async_id, this)?;
    Ok(())
}

/// The counters and private slots every new socket starts with.
fn reset_socket_state(c: &mut Context<'_>, this: RootId) -> Result<(), RootedError> {
    let zero = c.number(0.0);
    install_members(
        c,
        this,
        &[TableMember::Data(
            TableKey::Name("bytesRead"),
            TableDataValue::Capture(0),
        )],
        TableAttrs::HIDDEN,
        &[zero],
    )?;
    install_members(
        c,
        this,
        &[TableMember::Data(
            TableKey::Name("bytesWritten"),
            TableDataValue::Capture(0),
        )],
        TableAttrs::HIDDEN,
        &[zero],
    )?;
    install_members(
        c,
        this,
        &[TableMember::Data(
            TableKey::Name(TIMEOUT),
            TableDataValue::Capture(0),
        )],
        TableAttrs::HIDDEN,
        &[zero],
    )?;
    let null = c.null();
    set(c, this, "server", null)?;
    install_members(
        c,
        this,
        &[TableMember::Data(
            TableKey::Name("_server"),
            TableDataValue::Capture(0),
        )],
        TableAttrs::HIDDEN,
        &[null],
    )?;
    let null = c.null();
    install_members(
        c,
        this,
        &[TableMember::Data(
            TableKey::Name(TIMEOUT_TIMER),
            TableDataValue::Capture(0),
        )],
        TableAttrs::HIDDEN,
        &[null],
    )
}

/// `pending`: no connection has been established, or it has closed.
pub(crate) fn socket_pending(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let handle = get(c, this, "_handle")?;
    let pending = !c.truthy_rooted(handle)? || truthy(c, this, "connecting")?;
    Ok(c.boolean(pending))
}

pub(crate) fn socket_emit(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let event = arg(c, args, 0);
    match c.string_text(event)?.as_deref() {
        Some("connect") => {
            put_bool(c, this, "connecting", false)?;
            socket_reset_timeout(c, this, &[])?;
        }
        Some("close") => clear_timeout_timer(c, this)?,
        _ => {}
    }
    call_inherited(c, "emitter", "emit", this, args)
}

pub(crate) fn socket_set_encoding(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let encoding = arg(c, args, 0);
    let text = c.to_string(encoding)?;
    let text = c.string_rooted(&text);
    invoke(c, "encoding", &[this, text])?;
    call_inherited(c, "duplex", "setEncoding", this, &[encoding])?;
    Ok(this)
}

pub(crate) fn socket_ready_state(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let state = if truthy(c, this, "connecting")? {
        "opening"
    } else if truthy(c, this, "destroyed")? || truthy(c, this, "closed")? {
        "closed"
    } else {
        match (truthy(c, this, "readable")?, truthy(c, this, "writable")?) {
            (true, true) => "open",
            (true, false) => "readOnly",
            (false, true) => "writeOnly",
            (false, false) => "closed",
        }
    };
    Ok(c.string_rooted(state))
}

pub(crate) fn socket_buffer_size(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let handle = get(c, this, "_handle")?;
    if !c.truthy_rooted(handle)? {
        return Ok(c.undefined());
    }
    get(c, this, "writableLength")
}

fn number_of(c: &mut Context<'_>, object: RootId, name: &str) -> Result<f64, RootedError> {
    if !c.truthy_rooted(object)? {
        return Ok(0.0);
    }
    let value = get(c, object, name)?;
    Ok(c.rooted_value(value)
        .and_then(|value| value.as_number())
        .unwrap_or(0.0))
}

/// The bytes the stream holds, the transport queues, or an HTTP request still writes.
pub(crate) fn socket_writable_length(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let state = get(c, this, "_writableState")?;
    let stream = number_of(c, state, "length")?;
    let handle = get(c, this, "_handle")?;
    let native = number_of(c, handle, "writeQueueSize")?;
    let request = number_of(c, this, "__quenchHttpRequestWritePending")?;
    Ok(c.number(stream.max(native).max(request)))
}

pub(crate) fn socket_address(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    call_method(c, this, "_getsockname", &[])
}

pub(crate) fn socket_ref(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    reference(c, "socketReference", this, true)
}

pub(crate) fn socket_unref(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    reference(c, "socketReference", this, false)
}

pub(crate) fn socket_set_type_of_service(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Outcome {
    let value = arg(c, args, 0);
    let Some(number) = c
        .rooted_value(value)
        .and_then(|value| value.as_number())
        .filter(|number| !number.is_nan())
    else {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            c, value, "tos", "number",
        )?);
    };
    if number.fract() != 0.0 || !(0.0..=MAX_TYPE_OF_SERVICE).contains(&number) {
        let maximum = c.number(MAX_TYPE_OF_SERVICE);
        crate::modules::util_shared_vm::validate_integer(c, value, "tos", 0.0, maximum)?;
    }
    let handle = get(c, this, "_handle")?;
    if has_method(c, handle, "setTypeOfService")? {
        call_method(c, handle, "setTypeOfService", &[value])?;
    }
    Ok(this)
}

pub(crate) fn socket_get_type_of_service(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Outcome {
    let handle = get(c, this, "_handle")?;
    if has_method(c, handle, "getTypeOfService")? {
        return call_method(c, handle, "getTypeOfService", &[]);
    }
    Ok(c.number(0.0))
}

pub(crate) fn socket_reset_and_destroy(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let handle = get(c, this, "_handle")?;
    if !c.truthy_rooted(handle)? {
        let error = build_coded(
            c,
            ErrorClass::Error,
            crate::modules::codes::SOCKET_CLOSED,
            "Socket is closed",
        )?;
        call_method(c, this, "destroy", &[error])?;
    } else if truthy(c, this, "connecting")? {
        let table = c.host_function_data()?;
        let reset = c.host_function_named_with_data(
            crate::host::shared_vm::operation!("netSocketReset"),
            "",
            table,
        )?;
        let event = c.string_rooted("connect");
        call_method(c, this, "once", &[event, reset])?;
    } else {
        socket_reset(c, this, &[])?;
    }
    Ok(this)
}

pub(crate) fn socket_reset(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    put_bool(c, this, "resetAndClosing", true)?;
    call_method(c, this, "destroy", &[])
}
