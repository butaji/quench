//! `net.Server`: construction, the close protocol (drain, `close` announcement) and the
//! `listen` `signal` option.

use super::*;
use crate::host::shared_vm::marked_operation;
use crate::modules::event_target_shared_vm::{
    install_members, Attrs as TableAttrs, DataValue as TableDataValue, Key as TableKey,
    Member as TableMember,
};
use crate::modules::js;

/// The `Server` class as the net table's member.
const EXPORTED_SERVER: [Member; 1] = [Member::Data(Key::Name("Server"), DataValue::Capture(0))];

const SERVER_METHODS: &[Member] = &[
    table_method("listen", marked_operation!("netServerListenMethod")),
    table_method(
        "getConnections",
        marked_operation!("netServerGetConnectionsMethod"),
    ),
    table_method("address", marked_operation!("netServerAddressMethod")),
    table_method("emit", marked_operation!("netServerEmit")),
    table_method("close", marked_operation!("netServerCloseMethod")),
    table_method(
        "_emitCloseIfDrained",
        marked_operation!("netServerEmitCloseIfDrained"),
    ),
    table_method("ref", marked_operation!("netServerRef")),
    table_method("unref", marked_operation!("netServerUnref")),
];

/// Node's `nodejs.rejection` handler: a rejected connection listener destroys its socket.
fn define_rejection_handler(
    c: &mut Context<'_>,
    prototype: RootId,
    table: RootId,
) -> Result<(), RootedError> {
    let rejection = {
        let global = c.global_root()?;
        let symbol = get(c, global, "Symbol")?;
        let key = c.string_rooted("nodejs.rejection");
        call_method(c, symbol, "for", &[key])?
    };
    let rejection_member = [Member::Method(
        Method::keyed(
            Key::Rooted(rejection),
            crate::host::shared_vm::marked_operation!("netServerRejection"),
            MethodData::Capture(0),
        )
        .with_function_name(FunctionName::Empty),
    )];
    install_members(c, prototype, &rejection_member, Attrs::HIDDEN, &[table])?;
    Ok(())
}

/// The Server class on `table`: its constructor, emitter members and `listen` installation.
pub(super) fn build_class(
    c: &mut Context<'_>,
    table: RootId,
    operations: &Operations,
) -> Result<RootId, RootedError> {
    let server = c.host_constructor_named_with_data(
        crate::host::shared_vm::operation!("netServerConstruct"),
        "Server",
        table,
    )?;
    let prototype = get(c, server, "prototype")?;
    let emitter_prototype = get(c, operations.emitter, "prototype")?;
    c.set_prototype_rooted(prototype, emitter_prototype)?;
    c.set_prototype_rooted(server, operations.emitter)?;
    install_members(c, table, &EXPORTED_SERVER, Attrs::of(&[]), &[server])?;
    install_members(c, prototype, SERVER_METHODS, Attrs::HIDDEN, &[table])?;
    define_rejection_handler(c, prototype, table)?;
    let key = crate::modules::fs_shared_vm::classes::well_known_symbol(
        c,
        "asyncDispose",
        "nodejs.asyncDispose",
    )?;
    let dispose = [Member::Method(
        Method::keyed(
            Key::Rooted(key),
            crate::host::shared_vm::marked_operation!("netServerAsyncDispose"),
            MethodData::Plain,
        )
        .with_function_name(FunctionName::Exact("[Symbol.asyncDispose]")),
    )];
    install_members(c, prototype, &dispose, Attrs::HIDDEN, &[])?;
    crate::modules::net_server_listen::install(c, prototype)?;
    Ok(server)
}

/// Close the server when `signal` aborts (`listen({ signal })`).
fn close_on_abort(c: &mut Context<'_>, server: RootId, signal: RootId) -> Result<(), RootedError> {
    if !is_abort_signal(c, signal)? {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            c,
            signal,
            "options.signal",
            "AbortSignal",
        )?);
    }
    let close = get(c, server, "close")?;
    let data = c.array_rooted(&[close, server])?;
    let on_abort = c.host_function_named_with_data(
        crate::host::shared_vm::operation!("netServerAbortClose"),
        "",
        data,
    )?;
    if truthy(c, signal, "aborted")? {
        return crate::modules::stream_shared_vm::next_tick(c, on_abort, &[]);
    }
    listen_for_abort(c, server, signal, on_abort)
}

/// Whether `signal` is an AbortSignal-like object: it has `aborted` and an event listener API.
fn is_abort_signal(c: &mut Context<'_>, signal: RootId) -> Result<bool, RootedError> {
    let valid = c.is_object_rooted(signal)?
        && {
            let aborted = c.string_rooted("aborted");
            c.has_property_rooted(signal, aborted)?
        }
        && has_method(c, signal, "addEventListener")?
        && has_method(c, signal, "removeEventListener")?;
    Ok(valid)
}

/// Add `on_abort` to `signal`, detaching it once the server closes.
fn listen_for_abort(
    c: &mut Context<'_>,
    server: RootId,
    signal: RootId,
    on_abort: RootId,
) -> Result<(), RootedError> {
    let event = c.string_rooted("abort");
    let once = c.object_rooted()?;
    put_bool(c, once, "once", true)?;
    call_method(c, signal, "addEventListener", &[event, on_abort, once])?;
    let detach_data = c.array_rooted(&[signal, on_abort])?;
    let detach = c.host_function_named_with_data(
        crate::host::shared_vm::operation!("netServerAbortDetach"),
        "",
        detach_data,
    )?;
    let close_event = c.string_rooted("close");
    call_method(c, server, "once", &[close_event, detach])?;
    Ok(())
}

/// `new net.Server(options, connectionListener)`.
pub(crate) fn server_construct(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    if let Some(server) = construct_without_new(c, this, "Server", args)? {
        return Ok(server);
    }
    let options = arg(c, args, 0);
    let mut listener = arg(c, args, 1);
    invoke(c, "initServerEmitter", &[this])?;
    let null = c.null();
    set(c, this, "_handle", null)?;
    put_bool(c, this, "_unref", false)?;
    if c.is_callable_rooted(options)? {
        listener = options;
    }
    invoke(c, "serverOptions", &[options])?;
    if c.is_callable_rooted(listener)? {
        let event = c.string_rooted("connection");
        call_method(c, this, "on", &[event, listener])?;
    }
    invoke(c, "initServerOptions", &[this, options])?;
    Ok(this)
}

pub(crate) fn server_abort_close(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let data = c.host_function_data()?;
    let close = get(c, data, "0")?;
    let server = get(c, data, "1")?;
    c.call_rooted(close, server, &[])
}

pub(crate) fn server_abort_detach(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let data = c.host_function_data()?;
    let signal = get(c, data, "0")?;
    let listener = get(c, data, "1")?;
    let event = c.string_rooted("abort");
    call_method(c, signal, "removeEventListener", &[event, listener])
}

pub(crate) fn server_listen(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    for name in [CLOSE_SCHEDULED, CLOSE_EMITTED, CLOSE_STARTED] {
        let no = c.boolean(false);
        let install_key = c.string_rooted(name);
        install_members(
            c,
            this,
            &[TableMember::Data(
                TableKey::Rooted(install_key),
                TableDataValue::Capture(0),
            )],
            TableAttrs::HIDDEN,
            &[no],
        )?;
    }
    let options = arg(c, args, 0);
    if c.is_object_rooted(options)? {
        let signal = get(c, options, "signal")?;
        if !is_undefined(c, signal) {
            close_on_abort(c, this, signal)?;
        }
    }
    let listen = operation(c, "listen")?;
    c.call_rooted(listen, this, args)
}

pub(crate) fn server_get_connections(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Outcome {
    let callback = arg(c, args, 0);
    invoke(c, "getConnections", &[this, callback])
}

pub(crate) fn server_address(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let address = operation(c, "address")?;
    c.call_rooted(address, this, &[])
}

pub(crate) fn server_emit(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let event = arg(c, args, 0);
    if c.string_text(event)?.as_deref() == Some("close") && truthy(c, this, CLOSE_STARTED)? {
        if truthy(c, this, CLOSE_EMITTED)? {
            return Ok(c.boolean(false));
        }
        let yes = c.boolean(true);
        install_members(
            c,
            this,
            &[TableMember::Data(
                TableKey::Name(CLOSE_EMITTED),
                TableDataValue::Capture(0),
            )],
            TableAttrs::HIDDEN,
            &[yes],
        )?;
        let no = c.boolean(false);
        install_members(
            c,
            this,
            &[TableMember::Data(
                TableKey::Name(CLOSE_SCHEDULED),
                TableDataValue::Capture(0),
            )],
            TableAttrs::HIDDEN,
            &[no],
        )?;
    }
    call_inherited(c, "emitter", "emit", this, args)
}

pub(crate) fn server_close(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let yes = c.boolean(true);
    install_members(
        c,
        this,
        &[TableMember::Data(
            TableKey::Name(CLOSE_STARTED),
            TableDataValue::Capture(0),
        )],
        TableAttrs::HIDDEN,
        &[yes],
    )?;
    let close = operation(c, "close")?;
    let callback = arg(c, args, 0);
    let arguments: &[RootId] = if is_undefined(c, callback) {
        &[]
    } else {
        &[callback]
    };
    let result = c.call_rooted(close, this, arguments)?;
    server_emit_close_if_drained(c, this, &[])?;
    Ok(result)
}

fn server_drained(c: &mut Context<'_>, server: RootId) -> Result<bool, RootedError> {
    Ok(!truthy(c, server, "_handle")?
        && !truthy(c, server, "_connections")?
        && !truthy(c, server, CLOSE_EMITTED)?)
}

/// Node's drain rule: the close event follows the listener's close and the last connection.
pub(crate) fn server_emit_close_if_drained(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Outcome {
    if !server_drained(c, this)? || truthy(c, this, CLOSE_SCHEDULED)? {
        return Ok(this);
    }
    let yes = c.boolean(true);
    install_members(
        c,
        this,
        &[TableMember::Data(
            TableKey::Name(CLOSE_SCHEDULED),
            TableDataValue::Capture(0),
        )],
        TableAttrs::HIDDEN,
        &[yes],
    )?;
    let announce = c.host_function_named_with_data(
        crate::host::shared_vm::operation!("netServerAnnounceClose"),
        "",
        this,
    )?;
    crate::modules::stream_shared_vm::next_tick(c, announce, &[])?;
    Ok(this)
}

pub(crate) fn server_announce_close(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let server = c.host_function_data()?;
    let no = c.boolean(false);
    install_members(
        c,
        server,
        &[TableMember::Data(
            TableKey::Name(CLOSE_SCHEDULED),
            TableDataValue::Capture(0),
        )],
        TableAttrs::HIDDEN,
        &[no],
    )?;
    if server_drained(c, server)? {
        emit(c, server, "close", &[])?;
    }
    Ok(c.undefined())
}

/// `[Symbol.asyncDispose]()`: close the server unless it no longer listens.
pub(crate) fn server_async_dispose(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    if !truthy(c, this, "_handle")? {
        return crate::modules::util_module_shared_vm::disposed_promise(c);
    }
    crate::modules::util_module_shared_vm::close_promise(c, this)
}

pub(crate) fn server_ref(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    reference(c, "serverReference", this, true)
}

pub(crate) fn server_unref(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    reference(c, "serverReference", this, false)
}
