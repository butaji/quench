//! The `https` members: dispatch from `Https` to the server, session and request bodies.
use super::*;
use crate::modules::host_member_groups::member_groups;

const CONNECTION_OPTIONS_ARGUMENT: usize = 2;

member_groups! {
    enum HttpsGroup for Https {
        Server(ServerMember) => [Server, CreateServer, TlsClientError, Close, Agent, CreateConnection, GetName],
        Session(SessionMember) => [GetSession, KeepSocketAlive, CacheSession, EvictSession],
        Request(RequestMember) => [Request, Get, SessionArrived, SessionClosed],
    }
}

pub(crate) fn member(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    match HttpsGroup::of(current::<Https>(c)?) {
        HttpsGroup::Server(member) => server_member(c, this, args, member),
        HttpsGroup::Session(member) => session_member(c, this, args, member),
        HttpsGroup::Request(member) => request_member(c, args, member),
    }
}

fn server_member(c: &mut Context<'_>, this: RootId, args: &[RootId], member: ServerMember) -> Outcome {
    let undefined = c.undefined();
    let at = |index: usize| args.get(index).copied().unwrap_or(undefined);
    match member {
        ServerMember::Server => construct_server(c, this, at(0), at(1)),
        ServerMember::CreateServer => {
            let class = https_class(c, "Server")?;
            c.construct_rooted(class, class, &[at(0), at(1)])
        }
        ServerMember::TlsClientError => {
            let (error, connection) = (at(0), at(1));
            let event = c.string_rooted("clientError");
            let handled = call_method(c, this, "emit", &[event, error, connection])?;
            if !c.truthy_rooted(handled)? {
                call_method(c, connection, "destroy", &[error])?;
            }
            Ok(undefined)
        }
        ServerMember::Close => {
            server::pre_close(c, this)?;
            let tls = tls_module(c)?;
            let tls_server = get(c, tls, "Server")?;
            let prototype = get(c, tls_server, "prototype")?;
            let close = get(c, prototype, "close")?;
            c.call_rooted(close, this, args)?;
            Ok(this)
        }
        ServerMember::Agent => construct_agent(c, this, at(0)),
        ServerMember::CreateConnection => {
            create_connection(c, this, at(0), at(1), at(CONNECTION_OPTIONS_ARGUMENT))
        }
        ServerMember::GetName => {
            let name = name_of(c, this, at(0))?;
            Ok(c.string_rooted(&name))
        }
    }
}

fn session_member(c: &mut Context<'_>, this: RootId, args: &[RootId], member: SessionMember) -> Outcome {
    let undefined = c.undefined();
    let at = |index: usize| args.get(index).copied().unwrap_or(undefined);
    match member {
        SessionMember::GetSession => {
            let cache = get(c, this, "_sessionCache")?;
            let map = get(c, cache, "map")?;
            c.get_property_rooted(map, at(0))
        }
        SessionMember::KeepSocketAlive => {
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
        SessionMember::CacheSession => {
            cache_session(c, this, at(0), at(1))?;
            Ok(undefined)
        }
        SessionMember::EvictSession => {
            evict_session(c, this, at(0))?;
            Ok(undefined)
        }
    }
}

fn request_member(c: &mut Context<'_>, args: &[RootId], member: RequestMember) -> Outcome {
    let undefined = c.undefined();
    let at = |index: usize| args.get(index).copied().unwrap_or(undefined);
    match member {
        RequestMember::Request => {
            let [module] = captured(c)?;
            request(c, module, args)
        }
        RequestMember::Get => {
            let [module] = captured(c)?;
            let request = request(c, module, args)?;
            call_method(c, request, "end", &[])?;
            Ok(request)
        }
        RequestMember::SessionArrived => {
            let [agent, key] = captured(c)?;
            cache_session(c, agent, key, at(0))?;
            Ok(undefined)
        }
        RequestMember::SessionClosed => {
            let [agent, key] = captured(c)?;
            if c.truthy_rooted(at(0))? {
                evict_session(c, agent, key)?;
            }
            Ok(undefined)
        }
    }
}
