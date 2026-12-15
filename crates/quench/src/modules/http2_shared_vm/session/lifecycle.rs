//! Constructing a session: `new Http2Session` and its server and client forms, and the setup
//! once the socket connects, which applies the session's options to the connection.

use super::*;

/// `new Http2Session(type, options, socket)`, the type given by its number.
pub(super) fn construct(c: &mut Context<'_>, this: RootId, args: Arguments<'_>) -> Outcome {
    let session_type = session_type_value(c, args.at(0))?;
    initialize(c, this, session_type, args.at(1), args.at(SOCKET_ARGUMENT))?;
    Ok(args.undefined)
}

/// `new ServerHttp2Session(options, socket, server)`.
pub(super) fn construct_server(c: &mut Context<'_>, this: RootId, args: Arguments<'_>) -> Outcome {
    initialize(c, this, SessionType::Server, args.at(0), args.at(1))?;
    let server = args.at(SERVER_ARGUMENT);
    put_slot(c, this, Slot::Server, server)?;
    if c.is_object_rooted(server)? {
        let sessions = get_slot(c, server, Slot::Sessions)?;
        call_method(c, sessions, "add", &[this])?;
    }
    Ok(args.undefined)
}

/// `new ClientHttp2Session(options, socket)`.
pub(super) fn construct_client(c: &mut Context<'_>, this: RootId, args: Arguments<'_>) -> Outcome {
    initialize(c, this, SessionType::Client, args.at(0), args.at(1))?;
    let null = c.null();
    put_slot(c, this, Slot::PendingRequestCalls, null)?;
    Ok(args.undefined)
}

/// `Member::Setup`: the socket connected, so the session sets up on it, and the socket is
/// destroyed when setup throws.
pub(super) fn setup_connected(
    c: &mut Context<'_>,
    session: RootId,
    socket: RootId,
    session_type: SessionType,
    options: RootId,
) -> Result<(), RootedError> {
    if let Err(exception) = attempt(setup_handle(c, session, socket, session_type, options))? {
        call_method(c, socket, "destroy", &[exception])?;
    }
    Ok(())
}

/// `new Http2Session(type, options, socket)`: binds the socket, then sets up on it once it
/// connects.
fn initialize(
    c: &mut Context<'_>,
    this: RootId,
    session_type: SessionType,
    options: RootId,
    socket: RootId,
) -> Result<(), RootedError> {
    let emitter = crate::modules::stream_shared_vm::intrinsic(c, |i| {
        i.class(crate::modules::stream_shared_vm::Class::Emitter)
    })?;
    c.call_rooted(emitter, this, &[])?;
    bind_socket(c, this, socket)?;
    reset_slots(c, this, session_type, socket, options)?;
    register_handle(c, this, socket)?;
    start_setup(c, this, socket, session_type, options)
}

/// Bind the socket to the session, and listen for its errors and its close.
fn bind_socket(c: &mut Context<'_>, this: RootId, socket: RootId) -> Result<(), RootedError> {
    let bound = get_slot(c, socket, Slot::BoundSession)?;
    if !is_undefined(c, bound) {
        return Err(throw(c, Fault::SocketBound, &[]));
    }
    put_slot(c, socket, Slot::BoundSession, this)?;
    let socket_error = class(c, Class::SocketError)?;
    on(c, socket, "error", socket_error)?;
    let socket_close = class(c, Class::SocketClose)?;
    on(c, socket, "close", socket_close)
}

/// The session's slots before its socket connects: no flags, no goaway, no protocol yet.
fn reset_slots(
    c: &mut Context<'_>,
    this: RootId,
    session_type: SessionType,
    socket: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    put_slot_number(c, this, Slot::Flags, 0.0)?;
    put_slot_number(
        c,
        this,
        Slot::DestroyCode,
        f64::from(ErrorCode::NoError as u32),
    )?;
    let null = c.null();
    put_slot(c, this, Slot::GoawayCode, null)?;
    put_slot(c, this, Slot::GoawayLastStreamId, null)?;
    put_slot_number(c, this, Slot::PendingAck, 0.0)?;
    let undefined = c.undefined();
    put_slot(c, this, Slot::Encrypted, undefined)?;
    put_slot(c, this, Slot::AlpnProtocol, undefined)?;
    put_slot_number(c, this, Slot::Type, f64::from(session_type as u8))?;
    put_slot(c, this, Slot::Socket, socket)?;
    put_slot(c, this, Slot::Timeout, null)?;
    let strict = get(c, options, "strictSingleValueFields")?;
    put_slot(c, this, Slot::StrictSingleValueFields, strict)?;
    Ok(())
}

/// Register the session's host handle, which holds its object and its socket.
fn register_handle(c: &mut Context<'_>, this: RootId, socket: RootId) -> Result<(), RootedError> {
    let object = c.retain(this)?;
    let retained_socket = c.retain(socket)?;
    let key = with_state(c, |state| {
        let key = state.allocate();
        state.sessions.insert(
            key,
            SessionHandle {
                object,
                socket: retained_socket,
                connection: None,
                streams: Default::default(),
                pending: Vec::new(),
                settings_callbacks: Default::default(),
                ping_callbacks: Default::default(),
                driving: Driving::Idle,
                write: Schedule::Unscheduled,
                deferred: Default::default(),
                continuation: Schedule::Unscheduled,
            },
        );
        key
    });
    put_slot_number(c, this, Slot::Handle, key as f64)?;
    Ok(())
}

/// Disable the socket's Nagle delay and renegotiation, then set up once it connects.
fn start_setup(
    c: &mut Context<'_>,
    this: RootId,
    socket: RootId,
    session_type: SessionType,
    options: RootId,
) -> Result<(), RootedError> {
    let set_no_delay = get(c, socket, "setNoDelay")?;
    if c.is_callable_rooted(set_no_delay)? {
        c.call_rooted(set_no_delay, socket, &[])?;
    }
    let disable = get(c, socket, "disableRenegotiation")?;
    if c.is_callable_rooted(disable)? {
        c.call_rooted(disable, socket, &[])?;
    }
    let type_value = c.number(f64::from(session_type as u8));
    let setup = closure(c, Member::Setup, &[this, socket, type_value, options])?;
    if truthy_member(c, socket, "connecting")? || truthy_member(c, socket, "secureConnecting")? {
        let event = if truthy_member(c, socket, "encrypted")? {
            "secureConnect"
        } else {
            "connect"
        };
        once(c, socket, event, setup)?;
    } else {
        let undefined = c.undefined();
        c.call_rooted(setup, undefined, &[])?;
    }
    Ok(())
}

/// `setupHandle(socket, type, options)`.
fn setup_handle(
    c: &mut Context<'_>,
    session: RootId,
    socket: RootId,
    session_type: SessionType,
    options: RootId,
) -> Result<(), RootedError> {
    if destroyed(c, session)? {
        return emit_next_tick(c, session, "connect", &[session, socket]);
    }
    set_flag(c, session, session_flags::READY, true)?;
    let connection = Connection::new(session_type.role());
    let Some(key) = handle_of(c, session)? else {
        return Ok(());
    };
    with_state(c, |state| {
        if let Some(handle) = state.sessions.get_mut(&key) {
            handle.connection = Some(connection);
        }
    });
    let data = closure(c, Member::SocketData, &[session])?;
    on(c, socket, "data", data)?;
    adopt_alpn(c, session, socket)?;
    apply_options(c, session, session_type, options)?;
    emit_next_tick(c, session, "connect", &[session, socket])
}

/// The session's ALPN protocol and encryption, as its socket reports them.
fn adopt_alpn(c: &mut Context<'_>, session: RootId, socket: RootId) -> Result<(), RootedError> {
    if truthy_member(c, socket, "encrypted")? {
        let alpn = get(c, socket, "alpnProtocol")?;
        put_slot(c, session, Slot::AlpnProtocol, alpn)?;
        put_slot_bool(c, session, Slot::Encrypted, true)?;
    } else {
        let alpn = c.string_rooted(H2C);
        put_slot(c, session, Slot::AlpnProtocol, alpn)?;
        put_slot_bool(c, session, Slot::Encrypted, false)?;
    }
    Ok(())
}

/// The session options setup applies: its settings, its connection window and, for a server,
/// its origins.
fn apply_options(
    c: &mut Context<'_>,
    session: RootId,
    session_type: SessionType,
    options: RootId,
) -> Result<(), RootedError> {
    let given = get(c, options, "settings")?;
    let settings = if c.is_object_rooted(given)? {
        given
    } else {
        c.object_rooted()?
    };
    call_method(c, session, "settings", &[settings])?;
    let window = get(c, options, "connectionWindowSize")?;
    if let Some(window) = c.rooted_value(window).and_then(|value| value.as_number()) {
        with_connection(c, session, |connection| {
            connection.set_local_window_size(window as i64)
        })?;
    }
    if session_type == SessionType::Server {
        let origins = get(c, options, "origins")?;
        if c.is_array_rooted(origins)? {
            let origins = c.array_like_values_rooted(origins)?;
            call_method(c, session, "origin", &origins)?;
        }
    }
    Ok(())
}
