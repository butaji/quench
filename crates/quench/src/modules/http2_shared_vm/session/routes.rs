//! Routes the session's host functions to the family module holding each one: each member is
//! classified once, and its family answers it.

use super::*;
use crate::modules::host_member_groups::member_groups;

/// Each session member's family: the family answering the member, classified once.
member_groups! {
    enum SessionGroup for Member {
        Construction(ConstructionMember) => [Construct, ServerConstruct, ClientConstruct, Inspect, Socket],
        Readers(ReaderMember) => [Encrypted, AlpnProtocol, OriginSet, Connecting, Closed, Destroyed, Type, Server, PendingSettingsAck],
        StateReaders(StateReaderMember) => [GoawayCode, GoawayLastStreamId, State, LocalSettings, RemoteSettings],
        ProxyMembers(ProxyMember) => [ProxyGet, ProxySet, ProxyPrototype],
        Commands(CommandMember) => [SetNextStreamId, SetLocalWindowSize, Ping, Settings, Goaway, Destroy, Close, Ref, Unref],
        ProtocolCommands(ProtocolCommandMember) => [SetTimeout, OnTimeout, CaptureRejection, Altsvc, Origin, Request],
        SocketCallbacks(SocketCallbackMember) => [SocketError, SocketClose, SocketData, Setup, SocketEnded, DestroySocket],
        StreamCallbacks(StreamCallbackMember) => [SubmitSettings, SubmitGoaway, RequestOnConnect, RequestFailed, RunPendingRequests, PingCancelled],
        SessionCallbacks(SessionCallbackMember) => [EmitClose, ContinueDelivery, FlushWrites, MaybeDestroy, TimerFired, RequestAborted],
    }
}

/// Route a session member to its family.
pub(super) fn route(c: &mut Context<'_>, this: RootId, args: Arguments<'_>, member: Member) -> Outcome {
    match SessionGroup::of(member) {
        SessionGroup::Construction(member) => construction(c, this, args, member),
        SessionGroup::Readers(member) => readers(c, this, args, member),
        SessionGroup::StateReaders(member) => state_readers(c, this, args, member),
        SessionGroup::ProxyMembers(member) => proxy_members(c, this, args, member),
        SessionGroup::Commands(member) => commands(c, this, args, member),
        SessionGroup::ProtocolCommands(member) => protocol_commands(c, this, args, member),
        SessionGroup::SocketCallbacks(member) => socket_callbacks(c, this, args, member),
        SessionGroup::StreamCallbacks(member) => stream_callbacks(c, args, member),
        SessionGroup::SessionCallbacks(member) => session_callbacks(c, args, member),
    }
}

/// Construction, introspection and the socket proxy.
pub(super) fn construction(
    c: &mut Context<'_>,
    this: RootId,
    args: Arguments<'_>,
    member: ConstructionMember,
) -> Outcome {
    match member {
        ConstructionMember::Construct => lifecycle::construct(c, this, args),
        ConstructionMember::ServerConstruct => lifecycle::construct_server(c, this, args),
        ConstructionMember::ClientConstruct => lifecycle::construct_client(c, this, args),
        ConstructionMember::Inspect => properties::inspect(c, this, args),
        ConstructionMember::Socket => socket::socket_proxy(c, this),
    }
}

/// The session's flags and read-only properties.
fn readers(c: &mut Context<'_>, this: RootId, args: Arguments<'_>, member: ReaderMember) -> Outcome {
    match member {
        ReaderMember::Encrypted => get_slot(c, this, Slot::Encrypted),
        ReaderMember::AlpnProtocol => get_slot(c, this, Slot::AlpnProtocol),
        ReaderMember::OriginSet => properties::origin_set(c, this),
        ReaderMember::Connecting => connecting(c, this).map(|flag| c.boolean(flag)),
        ReaderMember::Closed => closed(c, this).map(|flag| c.boolean(flag)),
        ReaderMember::Destroyed => destroyed(c, this).map(|flag| c.boolean(flag)),
        ReaderMember::Type => get_slot(c, this, Slot::Type),
        ReaderMember::Server => get_slot(c, this, Slot::Server),
        ReaderMember::PendingSettingsAck => {
            slot_number(c, this, Slot::PendingAck).map(|pending| c.boolean(pending > 0.0))
        }
    }
}

/// The goaway fields, the state, the settings and the proxy's traps.
fn state_readers(
    c: &mut Context<'_>,
    this: RootId,
    args: Arguments<'_>,
    member: StateReaderMember,
) -> Outcome {
    match member {
        StateReaderMember::GoawayCode => properties::goaway_field(
            c,
            this,
            Slot::GoawayCode,
            f64::from(ErrorCode::NoError as u32),
        ),
        StateReaderMember::GoawayLastStreamId => {
            properties::goaway_field(c, this, Slot::GoawayLastStreamId, 0.0)
        }
        StateReaderMember::State => properties::session_state(c, this),
        StateReaderMember::LocalSettings => properties::settings_of(c, this, Slot::LocalSettings),
        StateReaderMember::RemoteSettings => properties::settings_of(c, this, Slot::RemoteSettings),
    }
}

/// The `Proxy` traps of `session.socket`.
fn proxy_members(
    c: &mut Context<'_>,
    this: RootId,
    args: Arguments<'_>,
    member: ProxyMember,
) -> Outcome {
    match member {
        ProxyMember::ProxyGet => socket::proxy_get(c, args.at(0), args.at(1)),
        ProxyMember::ProxySet => socket::proxy_set(c, args.at(0), args.at(1), args.at(TRAP_VALUE)),
        ProxyMember::ProxyPrototype => socket::proxy_prototype(c, args.at(0)),
    }
}

/// The session's methods that submit to the connection or end the session.
fn commands(c: &mut Context<'_>, this: RootId, args: Arguments<'_>, member: CommandMember) -> Outcome {
    match member {
        CommandMember::SetNextStreamId => control::set_next_stream_id(c, this, args),
        CommandMember::SetLocalWindowSize => control::set_local_window_size(c, this, args),
        CommandMember::Ping => control::ping(c, this, args.at(0), args.at(1)),
        CommandMember::Settings => {
            control::settings(c, this, args.at(0), args.at(1)).map(|()| args.undefined)
        }
        CommandMember::Goaway => control::goaway(c, this, args.values).map(|()| args.undefined),
        CommandMember::Destroy => teardown::destroy(c, this, args.values).map(|()| args.undefined),
        CommandMember::Close => teardown::close(c, this, args.at(0)).map(|()| args.undefined),
        CommandMember::Ref => socket::ref_socket(c, this, true),
        CommandMember::Unref => socket::ref_socket(c, this, false),
    }
}

/// The timer, the protocol's `altsvc` and `origin`, the request and the rejection capture.
fn protocol_commands(
    c: &mut Context<'_>,
    this: RootId,
    args: Arguments<'_>,
    member: ProtocolCommandMember,
) -> Outcome {
    match member {
        ProtocolCommandMember::SetTimeout => timers::set_timeout(c, this, args.at(0), args.at(1)),
        ProtocolCommandMember::OnTimeout => timers::on_timeout(c, this).map(|()| args.undefined),
        ProtocolCommandMember::CaptureRejection => teardown::capture_rejection(c, this, args),
        ProtocolCommandMember::Altsvc => control::altsvc(c, this, args.at(0), args.at(1)).map(|()| args.undefined),
        ProtocolCommandMember::Origin => control::origin(c, this, args.values).map(|()| args.undefined),
        ProtocolCommandMember::Request => requests::request(c, this, args.at(0), args.at(1)),
    }
}

/// The bound socket's events and the teardown and setup they start.
fn socket_callbacks(
    c: &mut Context<'_>,
    this: RootId,
    args: Arguments<'_>,
    member: SocketCallbackMember,
) -> Outcome {
    match member {
        SocketCallbackMember::SocketError => socket::socket_error(c, this, args.at(0)).map(|()| args.undefined),
        SocketCallbackMember::SocketClose => socket::socket_close(c, this).map(|()| args.undefined),
        SocketCallbackMember::SocketData => {
            let [session] = captured(c)?;
            delivery::receive(c, session, args.at(0)).map(|()| args.undefined)
        }
        SocketCallbackMember::Setup => {
            let [session, socket, session_type, options] = captured(c)?;
            let session_type = session_type_value(c, session_type)?;
            lifecycle::setup_connected(c, session, socket, session_type, options)
                .map(|()| args.undefined)
        }
        SocketCallbackMember::SocketEnded => {
            let [session, socket, error] = captured(c)?;
            teardown::socket_ended(c, session, socket, error).map(|()| args.undefined)
        }
        SocketCallbackMember::DestroySocket => {
            let [socket, error] = captured(c)?;
            call_method(c, socket, "destroy", &[error]).map(|_| args.undefined)
        }
    }
}

/// The deferred callbacks of submissions, requests and pings.
fn stream_callbacks(c: &mut Context<'_>, args: Arguments<'_>, member: StreamCallbackMember) -> Outcome {
    match member {
        StreamCallbackMember::SubmitSettings => {
            let [session, settings, callback] = captured(c)?;
            control::submit_settings(c, session, settings, callback).map(|()| args.undefined)
        }
        StreamCallbackMember::SubmitGoaway => {
            let [session, code, last, data] = captured(c)?;
            control::submit_goaway(c, session, code, last, data).map(|()| args.undefined)
        }
        StreamCallbackMember::RequestOnConnect => {
            let [stream] = captured(c)?;
            requests::request_on_connect(c, stream).map(|()| args.undefined)
        }
        StreamCallbackMember::RequestFailed => {
            let [stream, error] = captured(c)?;
            call_method(c, stream, "destroy", &[error]).map(|_| args.undefined)
        }
        StreamCallbackMember::RunPendingRequests => {
            let [session] = captured(c)?;
            requests::run_pending_requests(c, session).map(|()| args.undefined)
        }
        StreamCallbackMember::PingCancelled => {
            let [callback] = captured(c)?;
            control::ping_cancelled(c, callback).map(|()| args.undefined)
        }
    }
}

/// The session's own scheduled callbacks: its close, its deliveries, its timer and its aborts.
fn session_callbacks(c: &mut Context<'_>, args: Arguments<'_>, member: SessionCallbackMember) -> Outcome {
    match member {
        SessionCallbackMember::EmitClose => {
            let [session, error] = captured(c)?;
            teardown::emit_close(c, session, error).map(|()| args.undefined)
        }
        SessionCallbackMember::ContinueDelivery => {
            let [session] = captured(c)?;
            delivery::continue_delivery(c, session).map(|()| args.undefined)
        }
        SessionCallbackMember::FlushWrites => {
            let [session] = captured(c)?;
            delivery::flush_session(c, session).map(|()| args.undefined)
        }
        SessionCallbackMember::MaybeDestroy => {
            let [session] = captured(c)?;
            teardown::maybe_destroy(c, session, args.undefined).map(|()| args.undefined)
        }
        SessionCallbackMember::TimerFired => {
            let [target] = captured(c)?;
            call_method(c, target, "_onTimeout", &[]).map(|_| args.undefined)
        }
        SessionCallbackMember::RequestAborted => {
            let [stream, signal] = captured(c)?;
            requests::abort_request(c, stream, signal).map(|()| args.undefined)
        }
    }
}
