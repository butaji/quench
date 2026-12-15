//! `net.Socket` and `net.Server`: Node's public classes over the shared TCP and local-socket
//! transport. A Socket is a Duplex whose halves are the transport's socket operations; a
//! Server is an EventEmitter whose listener the transport owns. Every member reads the
//! module's operation table (its function data) for the transport operations it projects.

use crate::host::shared_vm::MarkedOperation;
use crate::modules::js::{
    arg, call_method, get, is_undefined, set, Context, Outcome, FOURTH_ARGUMENT, THIRD_ARGUMENT,
};
use crate::modules::node_errors_shared_vm::codes::Code;
use quench_runtime::{DescriptorFields, RootId, RootedError};

#[path = "net_class_shared_vm/connect.rs"]
mod connect;
#[path = "net_class_shared_vm/server.rs"]
mod server;
#[path = "net_class_shared_vm/socket.rs"]
mod socket;
#[path = "net_class_shared_vm/timers.rs"]
mod timers;
#[path = "net_class_shared_vm/writes.rs"]
mod writes;

pub(crate) use connect::{socket_connect, socket_report_error};
pub(crate) use server::{
    server_abort_close, server_abort_detach, server_address, server_announce_close,
    server_async_dispose, server_close, server_construct, server_emit,
    server_emit_close_if_drained, server_get_connections, server_listen, server_ref, server_unref,
};
pub(crate) use socket::{
    socket_address, socket_buffer_size, socket_construct, socket_emit, socket_get_type_of_service,
    socket_pending, socket_ready_state, socket_ref, socket_reset, socket_reset_and_destroy,
    socket_set_encoding, socket_set_type_of_service, socket_unref, socket_writable_length,
};
pub(crate) use timers::{
    clear_timeout_timer, socket_reset_timeout, socket_set_timeout, socket_timeout_fire,
    socket_unref_timer,
};
pub(crate) use writes::{
    socket_destroy_handle, socket_final, socket_write_chunks, socket_writev_part,
};

/// The transport operations, stream methods and symbols the members share.
pub(crate) struct Operations {
    pub(crate) connect: RootId,
    pub(crate) write: RootId,
    pub(crate) end: RootId,
    pub(crate) destroy: RootId,
    pub(crate) encoding: RootId,
    pub(crate) listen: RootId,
    pub(crate) close: RootId,
    pub(crate) address: RootId,
    pub(crate) account: RootId,
    pub(crate) endpoint: RootId,
    pub(crate) server_reference: RootId,
    pub(crate) socket_reference: RootId,
    pub(crate) unref_timeout: RootId,
    pub(crate) socket_options: RootId,
    pub(crate) server_options: RootId,
    pub(crate) init_end: RootId,
    pub(crate) readable_end: RootId,
    pub(crate) init_server_emitter: RootId,
    pub(crate) init_socket_options: RootId,
    pub(crate) set_no_delay: RootId,
    pub(crate) set_keep_alive: RootId,
    pub(crate) init_server_options: RootId,
    pub(crate) get_connections: RootId,
    pub(crate) initialize_read: RootId,
    pub(crate) read: RootId,
    pub(crate) end_stream: RootId,
    pub(crate) duplex: RootId,
    pub(crate) emitter: RootId,
    pub(crate) normalized_args: RootId,
    pub(crate) async_id: RootId,
}

impl Operations {
    fn table(&self) -> [(&'static str, RootId); 30] {
        [
            ("connect", self.connect),
            ("write", self.write),
            ("end", self.end),
            ("destroy", self.destroy),
            ("encoding", self.encoding),
            ("listen", self.listen),
            ("close", self.close),
            ("address", self.address),
            ("account", self.account),
            ("endpoint", self.endpoint),
            ("serverReference", self.server_reference),
            ("socketReference", self.socket_reference),
            ("unrefTimeout", self.unref_timeout),
            ("socketOptions", self.socket_options),
            ("serverOptions", self.server_options),
            ("initEnd", self.init_end),
            ("readableEnd", self.readable_end),
            ("initServerEmitter", self.init_server_emitter),
            ("initSocketOptions", self.init_socket_options),
            ("setNoDelay", self.set_no_delay),
            ("setKeepAlive", self.set_keep_alive),
            ("initServerOptions", self.init_server_options),
            ("getConnections", self.get_connections),
            ("initializeRead", self.initialize_read),
            ("read", self.read),
            ("endStream", self.end_stream),
            ("duplex", self.duplex),
            ("emitter", self.emitter),
            ("normalizedArgs", self.normalized_args),
            ("asyncId", self.async_id),
        ]
    }
}

/// The Socket's private timeout state: its duration and pending timer.
const TIMEOUT: &str = "_quenchTimeout";
const TIMEOUT_TIMER: &str = "_quenchTimeoutTimer";
/// The Server's close coalescing: native close completion and the drain rule both announce it.
const CLOSE_STARTED: &str = "_quenchCloseStarted";
const CLOSE_SCHEDULED: &str = "_quenchCloseScheduled";
const CLOSE_EMITTED: &str = "_quenchCloseEmitted";
/// The largest IP type-of-service byte.
const MAX_TYPE_OF_SERVICE: f64 = u8::MAX as f64;

fn put_bool(
    c: &mut Context<'_>,
    object: RootId,
    name: &str,
    value: bool,
) -> Result<(), RootedError> {
    let value = c.boolean(value);
    set(c, object, name, value)
}

fn truthy(c: &mut Context<'_>, object: RootId, name: &str) -> Result<bool, RootedError> {
    let value = get(c, object, name)?;
    c.truthy_rooted(value)
}

/// `object` is truthy and its member `name` is callable.
fn has_method(c: &mut Context<'_>, object: RootId, name: &str) -> Result<bool, RootedError> {
    if !c.truthy_rooted(object)? {
        return Ok(false);
    }
    let member = get(c, object, name)?;
    c.is_callable_rooted(member)
}

fn operation(c: &mut Context<'_>, name: &str) -> Outcome {
    let table = c.host_function_data()?;
    get(c, table, name)
}

/// Call the transport operation `name` with `args`.
fn invoke(c: &mut Context<'_>, name: &str, args: &[RootId]) -> Outcome {
    let function = operation(c, name)?;
    let undefined = c.undefined();
    c.call_rooted(function, undefined, args)
}

/// `Class.prototype.name.call(this, ...args)` for the stream or emitter class `class`.
fn call_inherited(
    c: &mut Context<'_>,
    class: &str,
    name: &str,
    this: RootId,
    args: &[RootId],
) -> Outcome {
    let class = operation(c, class)?;
    let prototype = get(c, class, "prototype")?;
    let function = get(c, prototype, name)?;
    c.call_rooted(function, this, args)
}

fn emit(c: &mut Context<'_>, target: RootId, event: &str, args: &[RootId]) -> Outcome {
    let event = c.string_rooted(event);
    let mut arguments = vec![event];
    arguments.extend_from_slice(args);
    call_method(c, target, "emit", &arguments)
}

fn coded(c: &mut Context<'_>, code: Code, message: &str) -> Outcome {
    let error = c.error_rooted(message)?;
    super::node_errors_shared_vm::decorate_error(c, error, code)?;
    Ok(error)
}

/// A method of `table`'s members: `(name, operation, function name)`.
fn define_methods(
    c: &mut Context<'_>,
    target: RootId,
    table: RootId,
    members: &[(&str, MarkedOperation)],
) -> Result<(), RootedError> {
    for &(name, operation) in members {
        let function = c.host_function_named_with_data(operation.id(), name, table)?;
        let key = c.string_rooted(name);
        c.define_data_property_rooted(target, key, function, true, false, true)?;
    }
    Ok(())
}

fn define_getter(
    c: &mut Context<'_>,
    target: RootId,
    table: RootId,
    name: &str,
    operation: MarkedOperation,
) -> Result<(), RootedError> {
    let getter = c.host_function_named_with_data(operation.id(), &format!("get {name}"), table)?;
    let key = c.string_rooted(name);
    let fields = DescriptorFields {
        get: Some(getter),
        set: Some(c.undefined()),
        enumerable: Some(false),
        configurable: Some(true),
        ..DescriptorFields::default()
    };
    c.define_property_fields_rooted(target, key, fields)?;
    Ok(())
}

fn reference(c: &mut Context<'_>, name: &str, this: RootId, referenced: bool) -> Outcome {
    let referenced = c.boolean(referenced);
    invoke(c, name, &[this, referenced])
}

/// A call without `new` constructs, unless it initializes an instance (`Socket.call(this)`).
fn construct_without_new(
    c: &mut Context<'_>,
    this: RootId,
    class: &str,
    args: &[RootId],
) -> Result<Option<RootId>, RootedError> {
    if c.new_target_rooted().is_some() {
        return Ok(None);
    }
    let class = operation(c, class)?;
    if c.is_object_rooted(this)? && c.instance_of_rooted(this, class)? {
        return Ok(None);
    }
    c.construct_rooted(class, class, args).map(Some)
}

/// The classes and factories `net` exports, by name.
pub(crate) fn build(
    c: &mut Context<'_>,
    operations: &Operations,
) -> Result<Vec<(&'static str, RootId)>, RootedError> {
    let table = c.null_object_rooted()?;
    for (name, value) in operations.table() {
        let key = c.string_rooted(name);
        c.define_data_property_rooted(table, key, value, false, false, false)?;
    }
    let socket = socket::build_class(c, table, operations)?;
    let server = server::build_class(c, table, operations)?;
    let (connect, create_server, normalize) = factories(c, table)?;
    crate::modules::net_socket_address::install(c, socket)?;
    Ok(vec![
        ("_normalizeArgs", normalize),
        ("connect", connect),
        ("createConnection", connect),
        ("createServer", create_server),
        ("Server", server),
        ("Socket", socket),
        ("Stream", socket),
    ])
}

/// The `connect`, `createServer` and `normalizeArgs` factories, in that order.
fn factories(c: &mut Context<'_>, table: RootId) -> Result<(RootId, RootId, RootId), RootedError> {
    let connect = c.host_function_named_with_data(
        crate::host::shared_vm::operation!("netConnectFactory"),
        "connect",
        table,
    )?;
    let create_server = c.host_function_named_with_data(
        crate::host::shared_vm::operation!("netCreateServer"),
        "createServer",
        table,
    )?;
    let normalize = c.host_function_named_with_data(
        crate::host::shared_vm::operation!("netNormalizeArgs"),
        "normalizeArgs",
        table,
    )?;
    Ok((connect, create_server, normalize))
}

/// `net.connect(...)` / `net.createConnection(...)`.
pub(crate) fn connect_factory(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let normalized = normalize_args(c, args)?;
    let options = get(c, normalized, "0")?;
    let yes = c.boolean(true);
    let options = invoke(c, "socketOptions", &[options, yes])?;
    let socket_class = operation(c, "Socket")?;
    let socket = c.construct_rooted(socket_class, socket_class, &[options])?;
    let timeout = {
        let options = get(c, normalized, "0")?;
        if c.is_object_rooted(options)? {
            get(c, options, "timeout")?
        } else {
            c.undefined()
        }
    };
    if !is_undefined(c, timeout) {
        call_method(c, socket, "setTimeout", &[timeout])?;
    }
    call_method(c, socket, "connect", &[normalized])
}

pub(crate) fn create_server(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let server = operation(c, "Server")?;
    let options = arg(c, args, 0);
    let listener = arg(c, args, 1);
    c.construct_rooted(server, server, &[options, listener])
}

/// Node's `normalizeArgs`: `[options, callback]`, marked as normalized.
fn normalize_args(c: &mut Context<'_>, args: &[RootId]) -> Outcome {
    let options = match args.first().copied() {
        None => c.object_rooted()?,
        Some(first) if c.is_object_rooted(first)? && !c.is_callable_rooted(first)? => first,
        Some(first) => {
            let options = c.object_rooted()?;
            let path_like = c.string_text(first)?.is_some() && {
                let number = c.to_number(first)?;
                number.is_nan() || number < 0.0
            };
            if path_like {
                set(c, options, "path", first)?;
            } else {
                set(c, options, "port", first)?;
                if let Some(host) = args.get(1).copied() {
                    if c.string_text(host)?.is_some() {
                        set(c, options, "host", host)?;
                    }
                }
            }
            options
        }
    };
    let last = args.last().copied().unwrap_or_else(|| c.undefined());
    let callback = if c.is_callable_rooted(last)? {
        last
    } else {
        c.null()
    };
    let normalized = c.array_rooted(&[options, callback])?;
    let marker = operation(c, "normalizedArgs")?;
    let yes = c.boolean(true);
    c.set_property_rooted(normalized, marker, yes, normalized)?;
    Ok(normalized)
}

pub(crate) fn normalize_args_export(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let list = arg(c, args, 0);
    let values = if c.is_object_rooted(list)? {
        c.array_like_values_rooted(list)?
    } else {
        Vec::new()
    };
    normalize_args(c, &values)
}

fn invoke_or_callback(
    c: &mut Context<'_>,
    name: &str,
    args: &[RootId],
    callback: RootId,
) -> Outcome {
    match crate::modules::stream_shared_vm::attempt(invoke(c, name, args))? {
        Ok(value) => Ok(value),
        Err(error) => {
            let undefined = c.undefined();
            c.call_rooted(callback, undefined, &[error])
        }
    }
}

pub(crate) fn socket_write_chunk(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (chunk, callback) = (arg(c, args, 0), arg(c, args, THIRD_ARGUMENT));
    invoke_or_callback(c, "write", &[this, chunk, callback], callback)?;
    Ok(c.undefined())
}

pub(crate) fn socket_write(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let chunk = arg(c, args, 0);
    let mut encoding = arg(c, args, 1);
    let mut callback = arg(c, args, THIRD_ARGUMENT);
    let accounted = arg(c, args, FOURTH_ARGUMENT);
    if c.is_callable_rooted(encoding)? {
        callback = encoding;
        encoding = c.undefined();
    }
    socket_reset_timeout(c, this, &[])?;
    invoke(c, "account", &[this, chunk, encoding, accounted])?;
    call_inherited(
        c,
        "duplex",
        "write",
        this,
        &[chunk, encoding, callback, accounted],
    )
}

pub(crate) fn socket_end(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let mut chunk = arg(c, args, 0);
    let mut encoding = arg(c, args, 1);
    let mut callback = arg(c, args, THIRD_ARGUMENT);
    if c.is_callable_rooted(chunk)? {
        callback = chunk;
        chunk = c.undefined();
        encoding = c.undefined();
    } else if c.is_callable_rooted(encoding)? {
        callback = encoding;
        encoding = c.undefined();
    }
    invoke(c, "endStream", &[this, chunk, encoding, callback])
}

pub(crate) fn server_rejection(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (error, event, socket) = (
        arg(c, args, 0),
        arg(c, args, 1),
        arg(c, args, THIRD_ARGUMENT),
    );
    if c.string_text(event)?.as_deref() == Some("connection") {
        call_method(c, socket, "destroy", &[error])?;
    } else {
        emit(c, this, "error", &[error])?;
    }
    Ok(c.undefined())
}
