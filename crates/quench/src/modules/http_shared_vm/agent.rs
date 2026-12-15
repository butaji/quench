//! `Agent` (lib/_http_agent.js): the pools of sockets per origin name — in use, free for
//! reuse, and requests waiting for one — and the socket lifecycle listeners that move
//! sockets between them.

#[path = "agent/construct.rs"]
mod construct;
#[path = "agent/pools.rs"]
mod pools;
#[path = "agent/sockets.rs"]
mod sockets;

use crate::modules::host_member_groups::member_groups;
use crate::modules::host_members::define_data;
use crate::modules::event_target_shared_vm::{Attrs, Key};
use super::{arguments, current, function, Class};
use crate::modules::https_shared_vm::GLOBAL_TIMEOUT;
use crate::modules::js::{arg, get, put, Context, Outcome};
use crate::modules::stream_shared_vm::{put_bool, put_number};
use quench_runtime::RootId;

crate::modules::host_members::members!(
    Member,
    "httpAgent",
    [
        Construct,
        GetName,
        AddRequest,
        CreateSocket,
        RemoveSocket,
        KeepSocketAlive,
        ReuseSocket,
        Destroy,
        /// The agent's own `free` listener.
        OnFree,
        /// `freeSocketErrorListener`, on an idle socket.
        FreeSocketError,
        /// `createSocket`'s `oncreate`, called at most once.
        SocketCreated,
        /// `addRequest`'s and `removeSocket`'s callbacks of `createSocket`.
        AssignCreated,
        FreeCreated,
        /// The socket listeners `installListeners` adds.
        SocketFree,
        SocketClose,
        SocketTimeout,
        SocketRemove,
        /// `maybeEnableKeylog`, the agent's `newListener` listener, which acts on the first
        /// `keylog` listener, and the `onkeylog` forwarder it then gives each socket.
        MaybeEnableKeylog,
        OnKeylog,
    ]
);

/// Node's `Agent` option defaults.
pub(crate) const DEFAULT_PORT: f64 = 80.0;
/// The schedulings a pool may hand out free sockets in.
const SCHEDULINGS: [&str; 2] = ["fifo", "lifo"];

pub(crate) fn build(c: &mut Context<'_>) -> Outcome {
    let emitter = crate::modules::stream_shared_vm::intrinsic(c, |i| {
        i.class(crate::modules::stream_shared_vm::Class::Emitter)
    })?;
    let class = super::constructor(c, Member::Construct, "Agent")?;
    crate::modules::stream_shared_vm::inherit(c, class, emitter)?;
    put_number(c, class, "defaultMaxSockets", f64::INFINITY)?;
    let prototype = get(c, class, "prototype")?;
    let net = super::class(c, Class::Net)?;
    let create_connection = get(c, net, "createConnection")?;
    let key = c.string_rooted("createConnection");
    define_data(c, prototype, &[(Key::Rooted(key), create_connection)], Attrs::ENUMERABLE)?;
    super::methods(
        c,
        prototype,
        &[
            ("getName", Member::GetName),
            ("addRequest", Member::AddRequest),
            ("createSocket", Member::CreateSocket),
            ("removeSocket", Member::RemoveSocket),
            ("keepSocketAlive", Member::KeepSocketAlive),
            ("reuseSocket", Member::ReuseSocket),
            ("destroy", Member::Destroy),
        ],
    )?;
    let listener = function(c, Member::FreeSocketError, "freeSocketErrorListener", &[])?;
    super::set_class(c, Class::FreeSocketError, listener)?;
    Ok(class)
}

/// `new Agent({ keepAlive: true, scheduling: 'lifo', timeout: 5000 })`.
pub(crate) fn global(c: &mut Context<'_>, agent: RootId) -> Outcome {
    let options = c.object_rooted()?;
    put_bool(c, options, "keepAlive", true)?;
    let lifo = c.string_rooted(SCHEDULINGS[1]);
    put(c, options, "scheduling", lifo)?;
    put_number(c, options, "timeout", GLOBAL_TIMEOUT)?;
    let undefined = c.undefined();
    put(c, options, "proxyEnv", undefined)?;
    c.construct_rooted(agent, agent, &[options])
}

member_groups! {
    enum AgentGroup for Member {
        Own(OwnMember) => [Construct, GetName],
        Method(MethodMember) => [AddRequest, CreateSocket, RemoveSocket, KeepSocketAlive, ReuseSocket, Destroy],
        Listener(ListenerMember) => [OnFree, FreeSocketError, SocketCreated, AssignCreated, FreeCreated],
        Socket(SocketMember) => [SocketFree, SocketClose, SocketTimeout, SocketRemove, MaybeEnableKeylog, OnKeylog],
    }
}

pub(crate) fn member(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    match AgentGroup::of(current::<Member>(c)?) {
        AgentGroup::Own(member) => own_member(c, this, args, member),
        AgentGroup::Method(member) => method_member(c, member, this, args),
        AgentGroup::Listener(member) => listener_member(c, member, this, args),
        AgentGroup::Socket(member) => socket_member(c, member, this, args),
    }
}

/// The agent's constructor and its `name` getter.
fn own_member(c: &mut Context<'_>, this: RootId, args: &[RootId], member: OwnMember) -> Outcome {
    match member {
        OwnMember::Construct => {
            let value = arg(c, args, 0);
            construct::construct(c, this, value)
        }
        OwnMember::GetName => {
            let value = arg(c, args, 0);
            let name = pools::name_of(c, value)?;
            Ok(c.string_rooted(&name))
        }
    }
}

/// The agent's prototype methods.
fn method_member(c: &mut Context<'_>, member: MethodMember, this: RootId, args: &[RootId]) -> Outcome {
    match member {
        MethodMember::AddRequest => {
            pools::add_request(c, this, args)?;
            Ok(c.undefined())
        }
        MethodMember::CreateSocket => {
            let [request, options, callback] = arguments(c, args);
            pools::create_socket(c, this, request, options, callback)?;
            Ok(c.undefined())
        }
        MethodMember::RemoveSocket => {
            let [socket, options] = arguments(c, args);
            pools::remove_socket(c, this, socket, options)?;
            Ok(c.undefined())
        }
        MethodMember::KeepSocketAlive => {
            let value = arg(c, args, 0);
            let alive = sockets::keep_socket_alive(c, this, value)?;
            Ok(c.boolean(alive))
        }
        MethodMember::ReuseSocket => {
            let (first, second) = (arg(c, args, 0), arg(c, args, 1));
            sockets::reuse_socket(c, first, second)
        }
        MethodMember::Destroy => pools::destroy_sockets(c, this),
    }
}

/// The agent's own listeners: the `free` listener and the create-socket callbacks.
fn listener_member(c: &mut Context<'_>, member: ListenerMember, this: RootId, args: &[RootId]) -> Outcome {
    match member {
        ListenerMember::OnFree => sockets::on_free(c, this, args),
        ListenerMember::FreeSocketError => sockets::free_socket_error(c, this),
        ListenerMember::SocketCreated => sockets::socket_created(c, args),
        ListenerMember::AssignCreated => sockets::assign_created(c, args),
        ListenerMember::FreeCreated => sockets::free_created(c, args),
    }
}

/// The listeners of a pooled socket and the agent's keylog forwarding.
fn socket_member(c: &mut Context<'_>, member: SocketMember, this: RootId, args: &[RootId]) -> Outcome {
    match member {
        SocketMember::SocketFree => sockets::socket_free(c),
        SocketMember::SocketClose => sockets::socket_close(c),
        SocketMember::SocketTimeout => sockets::socket_timeout(c),
        SocketMember::SocketRemove => sockets::socket_remove(c),
        SocketMember::MaybeEnableKeylog => {
            let value = arg(c, args, 0);
            sockets::maybe_enable_keylog(c, this, value)?;
            Ok(c.undefined())
        }
        SocketMember::OnKeylog => sockets::on_keylog(c, this, args),
    }
}
