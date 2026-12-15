//! Listener binds, connect paths and listen errors of the shared TCP projection.
use super::*;
use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use crate::modules::handle_state::RefState;

mod bind;
use crate::modules::node_errors_shared_vm::ErrorClass;
use bind::bind_listener;

pub(crate) fn listen_with_reuse_port(
    transport: &mut Transport,
    address: SocketAddr,
    reuse_port: bool,
    backlog: i32,
) -> Result<u64, std::io::Error> {
    let listener = bind_listener(address, reuse_port, backlog)?;
    listener.set_nonblocking(true)?;
    let id = transport.id().map_err(std::io::Error::other)?;
    transport
        .listeners
        .insert(id, Listener::new(ListenerSocket::Tcp(listener)));
    Ok(id)
}

// Node's net.Server.listen uses 511 when no backlog was supplied.
pub(crate) const DEFAULT_TCP_LISTEN_BACKLOG: i32 = 511;

pub(crate) fn convert_listen_backlog(
    context: &mut NativeContext<'_>,
    value: RootId,
) -> Result<i32, RootedError> {
    // TCPWrap::Listen uses ToInt32 after the JavaScript truthy default.
    // Apply ToNumber first so BigInt and Symbol preserve that conversion's error.
    let number = context.to_number(value)?;
    let number = context.number(number);
    let mask = context.number(crate::modules::net_socket_options::SIGNED_INTEGER_MASK);
    let bits =
        context.arithmetic_rooted(quench_runtime::NativeArithmetic::BitwiseAnd, number, mask)?;
    Ok(context.to_number(bits)? as i32)
}

pub(crate) fn reserve_lookup(transport: &mut Transport) -> Result<u64, String> {
    let id = transport.id()?;
    transport.connecting.insert(
        id,
        ConnectingSocket {
            completion: ConnectCompletion::ExternalLookup,
            referenced: RefState::Referenced,
            protocol: SocketProtocol::Tcp,
            options: TcpOptions::default(),
            read_demand: ReadDemand::Active,
            pending_write: Vec::new(),
        },
    );
    Ok(id)
}

pub(crate) fn is_looking_up(transport: &Transport, id: u64) -> bool {
    transport
        .connecting
        .get(&id)
        .is_some_and(|socket| matches!(socket.completion, ConnectCompletion::ExternalLookup))
}

pub(crate) fn connect_resolved(
    transport: &mut Transport,
    id: u64,
    addresses: Vec<String>,
    port: u16,
    local_address: Option<IpAddr>,
    local_port: u16,
) -> Result<(), String> {
    if !is_looking_up(transport, id) {
        return Ok(());
    }
    let (sender, receiver) = mpsc::channel();
    let wake = crate::modules::napi::thread_wake().ok();
    std::thread::Builder::new()
        .name(format!("quench-tcp-{id}"))
        .spawn(move || {
            let result = connect_first_address(addresses, port, local_address, local_port);
            let _ = sender.send(result);
            if let Some(wake) = &wake {
                crate::modules::napi::notify_wake(wake);
            }
        })
        .map_err(|error| format!("cannot start TCP connect: {error}"))?;
    transport
        .connecting
        .get_mut(&id)
        .expect("checked lookup owner")
        .completion = ConnectCompletion::NativeRequest(receiver);
    Ok(())
}

/// The first resolved destination that connects, as the non-blocking socket a completion carries.
fn connect_first_address(
    addresses: Vec<String>,
    port: u16,
    local_address: Option<IpAddr>,
    local_port: u16,
) -> Result<SocketStream, ConnectFailure> {
    let mut result = Err(TcpConnectFailure::EmptyDestinations);
    for address in addresses {
        result = connect_resolved_address(&address, port, local_address, local_port);
        if result.is_ok() {
            break;
        }
    }
    result
        .map(|stream| SocketStream::Plain(RawStream::Tcp(stream)))
        .and_then(|stream| {
            stream
                .set_nonblocking(true)
                .map(|()| stream)
                .map_err(TcpConnectFailure::Setup)
        })
        .map_err(ConnectFailure::Tcp)
}

pub(crate) fn address(transport: &Transport, listener: u64) -> Option<SocketAddr> {
    transport
        .listeners
        .get(&listener)
        .and_then(Listener::socket)
        .and_then(|listener| match listener {
            ListenerSocket::Tcp(listener) => listener.local_addr().ok(),
            #[cfg(unix)]
            ListenerSocket::Local { .. } => None,
        })
}

pub(crate) fn socket_address(
    transport: &Transport,
    id: u64,
    peer: bool,
) -> std::io::Result<SocketAddr> {
    match transport.sockets.get(&id).map(|socket| socket.stream.raw()) {
        Some(RawStream::Tcp(stream)) => {
            if peer {
                stream.peer_addr()
            } else {
                stream.local_addr()
            }
        }
        _ => Err(std::io::Error::from_raw_os_error(libc::EBADF)),
    }
}

fn connect_resolved_address(
    host: &str,
    port: u16,
    local_address: Option<IpAddr>,
    local_port: u16,
) -> Result<TcpStream, TcpConnectFailure> {
    let address = host
        .parse::<IpAddr>()
        .map(|ip| SocketAddr::new(ip, port))
        .map_err(|error| TcpConnectFailure::Connect {
            error: std::io::Error::new(std::io::ErrorKind::InvalidInput, error),
            address: SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), port),
        })?;
    if local_address.is_none() && local_port == 0 {
        return TcpStream::connect_timeout(&address, TCP_CONNECT_TIMEOUT)
            .map_err(|error| TcpConnectFailure::Connect { error, address });
    }

    let source_ip = local_address.unwrap_or_else(|| match address.ip() {
        IpAddr::V4(_) => IpAddr::V4(Ipv4Addr::UNSPECIFIED),
        IpAddr::V6(_) => IpAddr::V6(Ipv6Addr::UNSPECIFIED),
    });
    if source_ip.is_ipv4() != address.is_ipv4() {
        return Err(TcpConnectFailure::Connect {
            error: std::io::Error::from(std::io::ErrorKind::AddrNotAvailable),
            address,
        });
    }
    connect_from_source(address, source_ip, local_port)
}

/// Binds the source address, then connects to `address` within the connect timeout.
fn connect_from_source(
    address: SocketAddr,
    source_ip: IpAddr,
    local_port: u16,
) -> Result<TcpStream, TcpConnectFailure> {
    let socket = socket2::Socket::new(
        socket2::Domain::for_address(address),
        socket2::Type::STREAM,
        Some(socket2::Protocol::TCP),
    )
    .map_err(|error| TcpConnectFailure::Connect { error, address })?;
    socket
        .bind(&SocketAddr::new(source_ip, local_port).into())
        .map_err(|error| TcpConnectFailure::Connect { error, address })?;
    socket
        .connect_timeout(&address.into(), TCP_CONNECT_TIMEOUT)
        .map_err(|error| TcpConnectFailure::Connect { error, address })?;
    Ok(socket.into())
}

/// Argument slots of `net.connect`: the port, the host, then the options object.
const CONNECT_HOST_SLOT: usize = 2;
const CONNECT_OPTIONS_SLOT: usize = 3;

pub(crate) fn connect_operation(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let socket = args
        .first()
        .copied()
        .ok_or_else(|| RootedError::host("net.connect requires a socket"))?;
    let message = context.object_rooted()?;
    let socket_key = context.string_rooted("socket");
    install_members(
        context,
        message,
        &[Member::Data(Key::Rooted(socket_key), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[socket],
    )?;
    crate::modules::diagnostics_channel_shared_vm::publish_named(
        context,
        "net.client.socket",
        message,
    )?;
    #[cfg(unix)]
    if let Some(path) = args
        .get(1)
        .copied()
        .map(|root| context.string_text(root))
        .transpose()?
        .flatten()
    {
        return connect_local_socket(context, socket, path);
    }
    connect_tcp_socket(context, socket, args)
}

#[cfg(unix)]
fn connect_local_socket(
    context: &mut NativeContext<'_>,
    socket: RootId,
    path: String,
) -> Result<RootId, RootedError> {
    let shared = node_state(context);
    let bind_path = resolve_local_path(&shared.borrow().cwd, &path);
    let id =
        connect_local(&mut shared.borrow_mut().tcp, bind_path, path).map_err(RootedError::host)?;
    register_socket(context, socket, id)
}

fn connect_tcp_socket(
    context: &mut NativeContext<'_>,
    socket: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let port = connect_port(context, args)?;
    let host = connect_host(context, args)?;
    let options = args
        .get(CONNECT_OPTIONS_SLOT)
        .copied()
        .unwrap_or_else(|| context.undefined());
    if parse_ip(&host).is_none() {
        return start_name_lookup(context, socket, &host, port, options);
    }
    connect_ip_literal(context, socket, host, port, options)
}

fn connect_port(context: &mut NativeContext<'_>, args: &[RootId]) -> Result<u16, RootedError> {
    args.get(1)
        .and_then(|root| context.rooted_value(*root))
        .and_then(Value::as_number)
        .filter(|port| port.fract() == 0.0 && (0.0..=f64::from(u16::MAX)).contains(port))
        .map(|port| port as u16)
        .ok_or_else(|| RootedError::host("invalid TCP port"))
}

fn connect_host(context: &mut NativeContext<'_>, args: &[RootId]) -> Result<String, RootedError> {
    match args.get(CONNECT_HOST_SLOT).copied() {
        Some(host) => Ok(context
            .string_text(host)?
            .unwrap_or_else(|| "localhost".to_owned())),
        None => Ok("localhost".to_owned()),
    }
}

/// An IP-literal host connects directly, from the local source the options name.
fn connect_ip_literal(
    context: &mut NativeContext<'_>,
    socket: RootId,
    host: String,
    port: u16,
    options: RootId,
) -> Result<RootId, RootedError> {
    let shared = node_state(context);
    let id = reserve_lookup(&mut shared.borrow_mut().tcp).map_err(RootedError::host)?;
    register_socket(context, socket, id)?;
    crate::modules::net_options_shared_vm::connect_family_options(context, options)?;
    let (local_address, local_port) =
        crate::modules::net_options_shared_vm::connect_source(context, options)?;
    connect_resolved(
        &mut shared.borrow_mut().tcp,
        id,
        vec![host],
        port,
        local_address,
        local_port,
    )
    .map_err(RootedError::host)?;
    Ok(socket)
}

/// A host that is not an IP literal resolves through `net_lookup_shared_vm` first.
fn start_name_lookup(
    context: &mut NativeContext<'_>,
    socket: RootId,
    host: &str,
    port: u16,
    options: RootId,
) -> Result<RootId, RootedError> {
    let host_root = context.string_rooted(host);
    let port_root = context.number(f64::from(port));
    crate::modules::net_lookup_shared_vm::start(context, socket, host_root, port_root, options)
}

#[cfg(unix)]
pub(crate) fn listen_local_server(
    context: &mut NativeContext<'_>,
    server: RootId,
    path: &str,
) -> Result<RootId, RootedError> {
    let shared = node_state(context);
    let cwd = shared.borrow().cwd.clone();
    let bind_path = resolve_local_path(&cwd, path);
    let cleanup_path = cleanup_local_path(&cwd, path);
    let result = bind_path.and_then(|bind_path| {
        cleanup_path.and_then(|cleanup_path| {
            listen_local(
                &mut shared.borrow_mut().tcp,
                bind_path,
                path.to_owned(),
                cleanup_path,
                DEFAULT_TCP_LISTEN_BACKLOG,
            )
        })
    });
    match result {
        Ok(id) => register_server(context, server, id),
        Err(error) => queue_listen_error(context, server, error, path),
    }
}

pub(crate) fn register_server(
    context: &mut NativeContext<'_>,
    server: RootId,
    listener: u64,
) -> Result<RootId, RootedError> {
    let shared = node_state(context);
    let key = context.string_rooted("__quenchNetServerId");
    let value = context.number(listener as f64);
    if !context.set_property_rooted(server, key, value, server)? {
        return Err(RootedError::host("cannot tag net server"));
    }
    let retained = context.retain(server)?;
    shared.borrow_mut().net.servers.insert(
        listener,
        crate::host::node_host::NetServer {
            root: retained,
            listener,
            connections: Default::default(),
            phase: crate::host::node_host::NetServerPhase::PendingListen,
        },
    );
    crate::modules::net_reference_shared_vm::install(context, listener, server)?;
    Ok(server)
}

#[cfg(unix)]
pub(super) fn queue_listen_error(
    context: &mut NativeContext<'_>,
    server: RootId,
    os_error: std::io::Error,
    path: &str,
) -> Result<RootId, RootedError> {
    let errno = os_error.raw_os_error().map(|value| -f64::from(value));
    let code = errno
        .map(crate::modules::util_system_error_shared_vm::system_error_name)
        .unwrap_or_else(|| "UNKNOWN".to_owned());
    let reason = os_error.to_string();
    let reason = reason
        .split(" (os error")
        .next()
        .unwrap_or(&reason)
        .to_lowercase();
    let error = plain_text_coded(
        context,
        ErrorClass::Error,
        &code,
        &format!("listen {code}: {reason} {path}"),
    )?;
    define_pipe_error_fields(context, error, errno, path)?;
    let callback = context.host_function(crate::host::shared_vm::operation!("netListenError"))?;
    let receiver = context.undefined();
    crate::modules::shared_event_loop::queue_next_tick(
        context,
        callback,
        receiver,
        &[server, error],
    )?;
    Ok(server)
}

/// Node reports a pipe listen error with port -1.
#[cfg(unix)]
const PIPE_PORT: f64 = -1.0;

#[cfg(unix)]
fn define_pipe_error_fields(
    context: &mut NativeContext<'_>,
    error: RootId,
    errno: Option<f64>,
    path: &str,
) -> Result<(), RootedError> {
    for (name, text) in [("syscall", "listen"), ("address", path)] {
        let key = context.string_rooted(name);
        let value = context.string_rooted(text);
        install_members(
            context,
            error,
            &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
            Attrs::ENUMERABLE,
            &[value],
        )?;
    }
    if let Some(errno) = errno {
        let key = context.string_rooted("errno");
        let value = context.number(errno);
        install_members(
            context,
            error,
            &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
            Attrs::ENUMERABLE,
            &[value],
        )?;
    }
    let key = context.string_rooted("port");
    let pipe_port = context.number(PIPE_PORT);
    install_members(
        context,
        error,
        &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[pipe_port],
    )?;
    Ok(())
}

pub(crate) fn listen_error(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let server = args[0];
    let error = args[1];
    let key = context.string_rooted("listening");
    let no = context.boolean(false);
    context.set_property_rooted(server, key, no, server)?;
    let key = context.string_rooted("emit");
    let emit = context.get_property_rooted(server, key)?;
    let event = context.string_rooted("error");
    context.call_rooted(emit, server, &[event, error])?;
    Ok(context.undefined())
}
