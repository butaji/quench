//! `https` (lib/https.js): HTTP over TLS. Its `Server` is a `tls.Server` whose secure
//! connections the HTTP connection listener serves; its `Agent` is an HTTP agent whose
//! connections are `tls.connect` sockets, with a TLS session cache per origin.

use crate::modules::host_members::{captured, constructor, current, function, members, methods};
use crate::modules::http_shared_vm::server;
use crate::modules::js::{Context, Outcome, call_method, get, is_nullish, is_undefined, put};
use crate::modules::stream_shared_vm::{on, once, put_number};
use quench_runtime::{RootId, RootedError};

#[path = "https_shared_vm/agent_name.rs"]
mod agent_name;
#[path = "https_shared_vm/session_cache.rs"]
mod session_cache;

use agent_name::name_of;
use session_cache::{cache_session, evict_session};

members!(
    Https,
    "httpsMembers",
    [
        Server,
        CreateServer,
        TlsClientError,
        Close,
        Agent,
        CreateConnection,
        GetName,
        GetSession,
        KeepSocketAlive,
        CacheSession,
        EvictSession,
        Request,
        Get,
        /// The session cache's listeners on an agent's socket.
        SessionArrived,
        SessionClosed,
    ]
);

/// The port and scheme an HTTPS agent defaults to.
const DEFAULT_PORT: f64 = 443.0;
const PROTOCOL: &str = "https:";
/// The sessions an agent caches by default.
const DEFAULT_MAX_CACHED_SESSIONS: f64 = 100.0;
/// The protocol an HTTPS server negotiates by default.
const HTTP1_ALPN: &str = "http/1.1";
/// `http.globalAgent`'s options, which `https.globalAgent` shares.
pub(crate) const GLOBAL_TIMEOUT: f64 = 5000.0;

/// The number of the last request that brought its own `checkServerIdentity`
/// (`perRequestCheckServerIdentityIndex`): each such request has an origin of its own.
static PER_REQUEST_CHECK_INDEX: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The symbol marking a request's options, and the socket made for them, with that
/// number (`kPerRequestCheckServerIdentity`): such sockets neither share sessions nor
/// stay alive for reuse.
fn per_request_check_slot(c: &mut Context<'_>) -> Outcome {
    crate::host::shared_vm::commonjs::cached_native_binding(
        c,
        "\0https:perRequestCheckServerIdentity",
        |c| Ok(c.symbol_rooted(Some("per-request checkServerIdentity"))),
    )
}

fn per_request_check(c: &mut Context<'_>, holder: RootId) -> Outcome {
    let slot = per_request_check_slot(c)?;
    c.get_property_rooted(holder, slot)
}

pub(crate) fn module(c: &mut Context<'_>) -> Outcome {
    let http = crate::modules::http_shared_vm::module(c)?;
    let tls = crate::modules::tls_shared_vm::module(c)?;
    let tls_server = get(c, tls, "Server")?;
    let server = constructor(c, Https::Server, "Server")?;
    crate::modules::stream_shared_vm::inherit(c, server, tls_server)?;
    let prototype = get(c, server, "prototype")?;
    server::install_server_methods(c, prototype)?;
    methods(c, prototype, &[("close", Https::Close)])?;
    let http_agent = get(c, http, "Agent")?;
    let agent = constructor(c, Https::Agent, "Agent")?;
    crate::modules::stream_shared_vm::inherit(c, agent, http_agent)?;
    let prototype = get(c, agent, "prototype")?;
    methods(
        c,
        prototype,
        &[
            ("createConnection", Https::CreateConnection),
            ("getName", Https::GetName),
            ("_getSession", Https::GetSession),
            ("keepSocketAlive", Https::KeepSocketAlive),
            ("_cacheSession", Https::CacheSession),
            ("_evictSession", Https::EvictSession),
        ],
    )?;
    let module = c.object_rooted()?;
    put(c, module, "Agent", agent)?;
    let global_agent = new_global_agent(c, agent)?;
    put(c, module, "globalAgent", global_agent)?;
    put(c, module, "Server", server)?;
    for (name, member) in [
        ("createServer", Https::CreateServer),
        ("get", Https::Get),
        ("request", Https::Request),
    ] {
        let value = function(c, member, name, &[module])?;
        put(c, module, name, value)?;
    }
    Ok(module)
}

/// `https.globalAgent`: an agent whose keep-alive sockets are scheduled last-in first-out,
/// with the global timeout.
fn new_global_agent(c: &mut Context<'_>, agent: RootId) -> Outcome {
    let options = c.object_rooted()?;
    let yes = c.boolean(true);
    put(c, options, "keepAlive", yes)?;
    let lifo = c.string_rooted("lifo");
    put(c, options, "scheduling", lifo)?;
    put_number(c, options, "timeout", GLOBAL_TIMEOUT)?;
    c.construct_rooted(agent, agent, &[options])
}

fn tls_module(c: &mut Context<'_>) -> Outcome {
    crate::modules::tls_shared_vm::module(c)
}

fn https_class(c: &mut Context<'_>, name: &str) -> Outcome {
    let module = crate::host::shared_vm::commonjs::https_module(c)?;
    get(c, module, name)
}

/// The class a call without `new` constructs, unless it initializes an instance.
fn construct_without_new(
    c: &mut Context<'_>,
    this: RootId,
    name: &str,
) -> Result<Option<RootId>, RootedError> {
    if c.new_target_rooted().is_some() {
        return Ok(None);
    }
    let class = https_class(c, name)?;
    if c.is_object_rooted(this)? && c.instance_of_rooted(this, class)? {
        return Ok(None);
    }
    Ok(Some(class))
}

pub(crate) fn member(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let undefined = c.undefined();
    let at = |index: usize| args.get(index).copied().unwrap_or(undefined);
    match current::<Https>(c)? {
        Https::Server => construct_server(c, this, at(0), at(1)),
        Https::CreateServer => {
            let class = https_class(c, "Server")?;
            c.construct_rooted(class, class, &[at(0), at(1)])
        }
        Https::TlsClientError => {
            let (error, connection) = (at(0), at(1));
            let event = c.string_rooted("clientError");
            let handled = call_method(c, this, "emit", &[event, error, connection])?;
            if !c.truthy_rooted(handled)? {
                call_method(c, connection, "destroy", &[error])?;
            }
            Ok(undefined)
        }
        Https::Close => {
            server::pre_close(c, this)?;
            let tls = tls_module(c)?;
            let tls_server = get(c, tls, "Server")?;
            let prototype = get(c, tls_server, "prototype")?;
            let close = get(c, prototype, "close")?;
            c.call_rooted(close, this, args)?;
            Ok(this)
        }
        Https::Agent => construct_agent(c, this, at(0)),
        Https::CreateConnection => create_connection(c, this, at(0), at(1), at(2)),
        Https::GetName => {
            let name = name_of(c, this, at(0))?;
            Ok(c.string_rooted(&name))
        }
        Https::GetSession => {
            let cache = get(c, this, "_sessionCache")?;
            let map = get(c, cache, "map")?;
            c.get_property_rooted(map, at(0))
        }
        Https::KeepSocketAlive => {
            let isolated = per_request_check(c, at(0))?;
            if c.truthy_rooted(isolated)? {
                return Ok(c.boolean(false));
            }
            let http = crate::modules::http_shared_vm::module(c)?;
            let http_agent = get(c, http, "Agent")?;
            let prototype = get(c, http_agent, "prototype")?;
            let keep = get(c, prototype, "keepSocketAlive")?;
            c.call_rooted(keep, this, args)
        }
        Https::CacheSession => {
            cache_session(c, this, at(0), at(1))?;
            Ok(undefined)
        }
        Https::EvictSession => {
            evict_session(c, this, at(0))?;
            Ok(undefined)
        }
        Https::Request => {
            let [module] = captured(c)?;
            request(c, module, args)
        }
        Https::Get => {
            let [module] = captured(c)?;
            let request = request(c, module, args)?;
            call_method(c, request, "end", &[])?;
            Ok(request)
        }
        Https::SessionArrived => {
            let [agent, key] = captured(c)?;
            cache_session(c, agent, key, at(0))?;
            Ok(undefined)
        }
        Https::SessionClosed => {
            let [agent, key] = captured(c)?;
            if c.truthy_rooted(at(0))? {
                evict_session(c, agent, key)?;
            }
            Ok(undefined)
        }
    }
}

fn construct_server(
    c: &mut Context<'_>,
    this: RootId,
    options: RootId,
    listener: RootId,
) -> Outcome {
    if let Some(class) = construct_without_new(c, this, "Server")? {
        return c.construct_rooted(class, class, &[options, listener]);
    }
    let (options, listener) = server::server_options(c, options, listener)?;
    server::store_options(c, this, options)?;
    let tls_options = c.object_rooted()?;
    let yes = c.boolean(true);
    put(c, tls_options, "noDelay", yes)?;
    let protocols = server_alpn_protocols(c, options)?;
    put(c, tls_options, "ALPNProtocols", protocols)?;
    for key in c.enumerable_own_keys_rooted(options, true, true)? {
        let value = c.get_property_rooted(options, key)?;
        c.set_property_rooted(tls_options, key, value, tls_options)?;
    }
    let tls = tls_module(c)?;
    let tls_server = get(c, tls, "Server")?;
    let connection = crate::modules::http_shared_vm::connection_listener_function(c)?;
    c.call_rooted(tls_server, this, &[tls_options, connection])?;
    server::initialize_server(c, this, listener)?;
    let client_error = function(c, Https::TlsClientError, "addListener", &[])?;
    on(c, this, "tlsClientError", client_error)?;
    Ok(this)
}

/// The ALPN protocols a server offers. Only one of ALPNProtocols and ALPNCallback may be
/// set, so the HTTP/1.1 default applies only when neither is.
fn server_alpn_protocols(c: &mut Context<'_>, options: RootId) -> Outcome {
    let mut chosen = false;
    for name in ["ALPNProtocols", "ALPNCallback"] {
        let value = get(c, options, name)?;
        chosen |= c.truthy_rooted(value)?;
    }
    if chosen {
        return Ok(c.undefined());
    }
    let protocol = c.string_rooted(HTTP1_ALPN);
    c.array_rooted(&[protocol])
}

fn construct_agent(c: &mut Context<'_>, this: RootId, options: RootId) -> Outcome {
    if let Some(class) = construct_without_new(c, this, "Agent")? {
        return c.construct_rooted(class, class, &[options]);
    }
    let http = crate::modules::http_shared_vm::module(c)?;
    let http_agent = get(c, http, "Agent")?;
    c.call_rooted(http_agent, this, &[options])?;
    put_number(c, this, "defaultPort", DEFAULT_PORT)?;
    let protocol = c.string_rooted(PROTOCOL);
    put(c, this, "protocol", protocol)?;
    let own = get(c, this, "options")?;
    let cached = get(c, own, "maxCachedSessions")?;
    let cached = if is_undefined(c, cached) {
        c.number(DEFAULT_MAX_CACHED_SESSIONS)
    } else {
        cached
    };
    put(c, this, "maxCachedSessions", cached)?;
    let cache = c.object_rooted()?;
    let map = c.object_rooted()?;
    put(c, cache, "map", map)?;
    let list = c.array_rooted(&[])?;
    put(c, cache, "list", list)?;
    put(c, this, "_sessionCache", cache)?;
    Ok(this)
}

fn copy_into(c: &mut Context<'_>, target: RootId, source: RootId) -> Result<(), RootedError> {
    for key in c.enumerable_own_keys_rooted(source, true, true)? {
        let value = c.get_property_rooted(source, key)?;
        c.set_property_rooted(target, key, value, target)?;
    }
    Ok(())
}

/// The options a socket connects with: the port when it is an object, else a copy of the
/// host object or else of the given options.
fn connect_options(
    c: &mut Context<'_>,
    port: RootId,
    host: RootId,
    options: RootId,
) -> Result<RootId, RootedError> {
    if c.is_object_rooted(port)? {
        return Ok(port);
    }
    let copy = c.object_rooted()?;
    if c.is_object_rooted(host)? {
        copy_into(c, copy, host)?;
    } else if c.is_object_rooted(options)? {
        copy_into(c, copy, options)?;
    }
    Ok(copy)
}

/// The options of a keyed socket that resumes its origin's cached session, when the agent
/// holds one.
fn resumed_options(
    c: &mut Context<'_>,
    this: RootId,
    key: RootId,
    options: RootId,
) -> Result<RootId, RootedError> {
    let session = call_method(c, this, "_getSession", &[key])?;
    if !c.truthy_rooted(session)? {
        return Ok(options);
    }
    let resumed = c.object_rooted()?;
    put(c, resumed, "session", session)?;
    copy_into(c, resumed, options)?;
    Ok(resumed)
}

/// `createConnection(port, host, options)`: a `tls.connect` socket resuming, then caching,
/// its origin's session.
fn create_connection(
    c: &mut Context<'_>,
    this: RootId,
    port: RootId,
    host: RootId,
    options: RootId,
) -> Outcome {
    let mut options = connect_options(c, port, host, options)?;
    if c.rooted_value(port)
        .and_then(|value| value.as_number())
        .is_some()
    {
        put(c, options, "port", port)?;
    }
    if c.string_text(host)?.is_some() {
        put(c, options, "host", host)?;
    }
    let key = get(c, options, "_agentKey")?;
    let isolated = per_request_check(c, options)?;
    let keyed = c.truthy_rooted(key)? && !c.truthy_rooted(isolated)?;
    if keyed {
        options = resumed_options(c, this, key, options)?;
    }
    let tls = tls_module(c)?;
    let socket = call_method(c, tls, "connect", &[options])?;
    if c.truthy_rooted(isolated)? {
        let slot = per_request_check_slot(c)?;
        let yes = c.boolean(true);
        c.set_property_rooted(socket, slot, yes, socket)?;
    }
    if keyed {
        let arrived = function(c, Https::SessionArrived, "", &[this, key])?;
        on(c, socket, "session", arrived)?;
        let closed = function(c, Https::SessionClosed, "", &[this, key])?;
        once(c, socket, "close", closed)?;
    }
    Ok(socket)
}

/// `hasAgentCheckServerIdentity(options)`: whether the request's agent (the global one by
/// default) brings its own `checkServerIdentity`.
fn agent_checks_identity(
    c: &mut Context<'_>,
    options: RootId,
    global_agent: RootId,
) -> Result<bool, RootedError> {
    let agent = get(c, options, "agent")?;
    if c.rooted_value(agent)
        .is_some_and(|value| value.as_bool() == Some(false))
    {
        return Ok(false);
    }
    let agent = if is_nullish(c, agent) {
        let create = get(c, options, "createConnection")?;
        if c.is_callable_rooted(create)? {
            return Ok(false);
        }
        global_agent
    } else {
        agent
    };
    if !c.is_object_rooted(agent)? {
        return Ok(false);
    }
    let agent_options = get(c, agent, "options")?;
    if !c.is_object_rooted(agent_options)? {
        return Ok(false);
    }
    let check = get(c, agent_options, "checkServerIdentity")?;
    Ok(!is_undefined(c, check))
}

/// A request whose `checkServerIdentity` is neither the TLS default nor brought by its agent
/// gets the next per-request number, so that its socket has an origin of its own.
fn mark_per_request_check(
    c: &mut Context<'_>,
    options: RootId,
    default_agent: RootId,
) -> Result<(), RootedError> {
    let check = get(c, options, "checkServerIdentity")?;
    if is_undefined(c, check) {
        return Ok(());
    }
    let tls = tls_module(c)?;
    let default_check = get(c, tls, "checkServerIdentity")?;
    if c.strict_equal_rooted(check, default_check)?
        || agent_checks_identity(c, options, default_agent)?
    {
        return Ok(());
    }
    let index = PER_REQUEST_CHECK_INDEX.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
    let slot = per_request_check_slot(c)?;
    let index = c.number(index as f64);
    c.set_property_rooted(options, slot, index, options)
        .map(drop)
}

/// `https.request(...args)`: the options of a URL and the given options, with the module's
/// `globalAgent` as the default agent, for a `ClientRequest`.
fn request(c: &mut Context<'_>, module: RootId, args: &[RootId]) -> Outcome {
    let mut rest = args.iter().copied().peekable();
    let mut options = c.object_rooted()?;
    if let Some(&first) = rest.peek() {
        if c.string_text(first)?.is_some() {
            rest.next();
            let global = c.global_root()?;
            // A lazy global read by name: its initializer is linked with this read.
            let _ = crate::host::shared_vm::operation!("utilLazyPropertyInitialize");
            let url_class = get(c, global, "URL")?;
            let url = c.construct_rooted(url_class, url_class, &[first])?;
            let undefined = c.undefined();
            options = crate::modules::url_shared_vm::url_to_http_options(c, undefined, &[url])?;
        } else if crate::modules::url_shared_vm::is_url_like(c, first)? {
            rest.next();
            let undefined = c.undefined();
            options = crate::modules::url_shared_vm::url_to_http_options(c, undefined, &[first])?;
        }
    }
    if let Some(&next) = rest.peek() {
        if c.truthy_rooted(next)? && !c.is_callable_rooted(next)? {
            rest.next();
            copy_into(c, options, next)?;
        }
    }
    let default_agent = get(c, module, "globalAgent")?;
    mark_per_request_check(c, options, default_agent)?;
    put(c, options, "_defaultAgent", default_agent)?;
    let mut values = vec![options];
    values.extend(rest);
    let http = crate::modules::http_shared_vm::module(c)?;
    let class = get(c, http, "ClientRequest")?;
    c.construct_rooted(class, class, &values)
}
