//! The `https` members: dispatch from `Https` to the server, session and request bodies.
use super::*;

const CONNECTION_OPTIONS_ARGUMENT: usize = 2;

pub(crate) fn member(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let member = current::<Https>(c)?;
    match member {
        Https::Server
        | Https::CreateServer
        | Https::TlsClientError
        | Https::Close
        | Https::Agent
        | Https::CreateConnection
        | Https::GetName => server_member(c, this, args, member),
        Https::GetSession | Https::KeepSocketAlive | Https::CacheSession | Https::EvictSession => {
            session_member(c, this, args, member)
        }
        Https::Request | Https::Get | Https::SessionArrived | Https::SessionClosed => {
            request_member(c, args, member)
        }
    }
}

fn server_member(c: &mut Context<'_>, this: RootId, args: &[RootId], member: Https) -> Outcome {
    let undefined = c.undefined();
    let at = |index: usize| args.get(index).copied().unwrap_or(undefined);
    match member {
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
        Https::CreateConnection => {
            create_connection(c, this, at(0), at(1), at(CONNECTION_OPTIONS_ARGUMENT))
        }
        Https::GetName => {
            let name = name_of(c, this, at(0))?;
            Ok(c.string_rooted(&name))
        }
        Https::GetSession
        | Https::KeepSocketAlive
        | Https::CacheSession
        | Https::EvictSession
        | Https::Request
        | Https::Get
        | Https::SessionArrived
        | Https::SessionClosed => unreachable!("only the server members route to server_member"),
    }
}

fn session_member(c: &mut Context<'_>, this: RootId, args: &[RootId], member: Https) -> Outcome {
    let undefined = c.undefined();
    let at = |index: usize| args.get(index).copied().unwrap_or(undefined);
    match member {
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
        Https::Server
        | Https::CreateServer
        | Https::TlsClientError
        | Https::Close
        | Https::Agent
        | Https::CreateConnection
        | Https::GetName
        | Https::Request
        | Https::Get
        | Https::SessionArrived
        | Https::SessionClosed => unreachable!("only the session members route to session_member"),
    }
}

fn request_member(c: &mut Context<'_>, args: &[RootId], member: Https) -> Outcome {
    let undefined = c.undefined();
    let at = |index: usize| args.get(index).copied().unwrap_or(undefined);
    match member {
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
        Https::Server
        | Https::CreateServer
        | Https::TlsClientError
        | Https::Close
        | Https::Agent
        | Https::CreateConnection
        | Https::GetName
        | Https::GetSession
        | Https::KeepSocketAlive
        | Https::CacheSession
        | Https::EvictSession => unreachable!("only the request members route to request_member"),
    }
}
