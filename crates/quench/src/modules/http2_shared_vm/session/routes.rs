//! Routes the session's host functions to the family module holding each one. The routes form a
//! chain: each family answers the members it owns and passes the rest on to the next family.

use super::*;

/// Construction, introspection and the socket proxy.
pub(super) fn construction(
    c: &mut Context<'_>,
    this: RootId,
    args: Arguments<'_>,
    member: Member,
) -> Outcome {
    match member {
        Member::Construct => lifecycle::construct(c, this, args),
        Member::ServerConstruct => lifecycle::construct_server(c, this, args),
        Member::ClientConstruct => lifecycle::construct_client(c, this, args),
        Member::Inspect => properties::inspect(c, this, args),
        Member::Socket => socket::socket_proxy(c, this),
        _ => readers(c, this, args, member),
    }
}

/// The session's flags and read-only properties.
fn readers(c: &mut Context<'_>, this: RootId, args: Arguments<'_>, member: Member) -> Outcome {
    match member {
        Member::Encrypted => get_slot(c, this, Slot::Encrypted),
        Member::AlpnProtocol => get_slot(c, this, Slot::AlpnProtocol),
        Member::OriginSet => properties::origin_set(c, this),
        Member::Connecting => connecting(c, this).map(|flag| c.boolean(flag)),
        Member::Closed => closed(c, this).map(|flag| c.boolean(flag)),
        Member::Destroyed => destroyed(c, this).map(|flag| c.boolean(flag)),
        Member::Type => get_slot(c, this, Slot::Type),
        Member::Server => get_slot(c, this, Slot::Server),
        Member::PendingSettingsAck => {
            slot_number(c, this, Slot::PendingAck).map(|pending| c.boolean(pending > 0.0))
        }
        _ => state_readers(c, this, args, member),
    }
}

/// The goaway fields, the state, the settings and the proxy's traps.
fn state_readers(
    c: &mut Context<'_>,
    this: RootId,
    args: Arguments<'_>,
    member: Member,
) -> Outcome {
    match member {
        Member::GoawayCode => properties::goaway_field(
            c,
            this,
            Slot::GoawayCode,
            f64::from(ErrorCode::NoError as u32),
        ),
        Member::GoawayLastStreamId => {
            properties::goaway_field(c, this, Slot::GoawayLastStreamId, 0.0)
        }
        Member::State => properties::session_state(c, this),
        Member::LocalSettings => properties::settings_of(c, this, Slot::LocalSettings),
        Member::RemoteSettings => properties::settings_of(c, this, Slot::RemoteSettings),
        _ => proxy_members(c, this, args, member),
    }
}

/// The `Proxy` traps of `session.socket`.
fn proxy_members(
    c: &mut Context<'_>,
    this: RootId,
    args: Arguments<'_>,
    member: Member,
) -> Outcome {
    match member {
        Member::ProxyGet => socket::proxy_get(c, args.at(0), args.at(1)),
        Member::ProxySet => socket::proxy_set(c, args.at(0), args.at(1), args.at(TRAP_VALUE)),
        Member::ProxyPrototype => socket::proxy_prototype(c, args.at(0)),
        _ => commands(c, this, args, member),
    }
}

/// The session's methods that submit to the connection or end the session.
fn commands(c: &mut Context<'_>, this: RootId, args: Arguments<'_>, member: Member) -> Outcome {
    match member {
        Member::SetNextStreamId => control::set_next_stream_id(c, this, args),
        Member::SetLocalWindowSize => control::set_local_window_size(c, this, args),
        Member::Ping => control::ping(c, this, args.at(0), args.at(1)),
        Member::Settings => {
            control::settings(c, this, args.at(0), args.at(1)).map(|()| args.undefined)
        }
        Member::Goaway => control::goaway(c, this, args.values).map(|()| args.undefined),
        Member::Destroy => teardown::destroy(c, this, args.values).map(|()| args.undefined),
        Member::Close => teardown::close(c, this, args.at(0)).map(|()| args.undefined),
        Member::Ref | Member::Unref => socket::ref_socket(c, this, member),
        _ => protocol_commands(c, this, args, member),
    }
}

/// The timer, the protocol's `altsvc` and `origin`, the request and the rejection capture.
fn protocol_commands(
    c: &mut Context<'_>,
    this: RootId,
    args: Arguments<'_>,
    member: Member,
) -> Outcome {
    match member {
        Member::SetTimeout => timers::set_timeout(c, this, args.at(0), args.at(1)),
        Member::OnTimeout => timers::on_timeout(c, this).map(|()| args.undefined),
        Member::CaptureRejection => teardown::capture_rejection(c, this, args),
        Member::Altsvc => control::altsvc(c, this, args.at(0), args.at(1)).map(|()| args.undefined),
        Member::Origin => control::origin(c, this, args.values).map(|()| args.undefined),
        Member::Request => requests::request(c, this, args.at(0), args.at(1)),
        _ => socket_callbacks(c, this, args, member),
    }
}

/// The bound socket's events and the teardown and setup they start.
fn socket_callbacks(
    c: &mut Context<'_>,
    this: RootId,
    args: Arguments<'_>,
    member: Member,
) -> Outcome {
    match member {
        Member::SocketError => socket::socket_error(c, this, args.at(0)).map(|()| args.undefined),
        Member::SocketClose => socket::socket_close(c, this).map(|()| args.undefined),
        Member::SocketData => {
            let [session] = captured(c)?;
            delivery::receive(c, session, args.at(0)).map(|()| args.undefined)
        }
        Member::Setup => {
            let [session, socket, session_type, options] = captured(c)?;
            let session_type = session_type_value(c, session_type)?;
            lifecycle::setup_connected(c, session, socket, session_type, options)
                .map(|()| args.undefined)
        }
        Member::SocketEnded => {
            let [session, socket, error] = captured(c)?;
            teardown::socket_ended(c, session, socket, error).map(|()| args.undefined)
        }
        Member::DestroySocket => {
            let [socket, error] = captured(c)?;
            call_method(c, socket, "destroy", &[error]).map(|_| args.undefined)
        }
        _ => stream_callbacks(c, args, member),
    }
}

/// The deferred callbacks of submissions, requests and pings.
fn stream_callbacks(c: &mut Context<'_>, args: Arguments<'_>, member: Member) -> Outcome {
    match member {
        Member::SubmitSettings => {
            let [session, settings, callback] = captured(c)?;
            control::submit_settings(c, session, settings, callback).map(|()| args.undefined)
        }
        Member::SubmitGoaway => {
            let [session, code, last, data] = captured(c)?;
            control::submit_goaway(c, session, code, last, data).map(|()| args.undefined)
        }
        Member::RequestOnConnect => {
            let [stream] = captured(c)?;
            requests::request_on_connect(c, stream).map(|()| args.undefined)
        }
        Member::RequestFailed => {
            let [stream, error] = captured(c)?;
            call_method(c, stream, "destroy", &[error]).map(|_| args.undefined)
        }
        Member::RunPendingRequests => {
            let [session] = captured(c)?;
            requests::run_pending_requests(c, session).map(|()| args.undefined)
        }
        Member::PingCancelled => {
            let [callback] = captured(c)?;
            control::ping_cancelled(c, callback).map(|()| args.undefined)
        }
        _ => session_callbacks(c, args, member),
    }
}

/// The session's own scheduled callbacks: its close, its deliveries, its timer and its aborts.
fn session_callbacks(c: &mut Context<'_>, args: Arguments<'_>, member: Member) -> Outcome {
    match member {
        Member::EmitClose => {
            let [session, error] = captured(c)?;
            teardown::emit_close(c, session, error).map(|()| args.undefined)
        }
        Member::ContinueDelivery => {
            let [session] = captured(c)?;
            delivery::continue_delivery(c, session).map(|()| args.undefined)
        }
        Member::FlushWrites => {
            let [session] = captured(c)?;
            delivery::flush_session(c, session).map(|()| args.undefined)
        }
        Member::MaybeDestroy => {
            let [session] = captured(c)?;
            teardown::maybe_destroy(c, session, args.undefined).map(|()| args.undefined)
        }
        Member::TimerFired => {
            let [target] = captured(c)?;
            call_method(c, target, "_onTimeout", &[]).map(|_| args.undefined)
        }
        Member::RequestAborted => {
            let [stream, signal] = captured(c)?;
            requests::abort_request(c, stream, signal).map(|()| args.undefined)
        }
        _ => unreachable!("every session member has a family"),
    }
}
