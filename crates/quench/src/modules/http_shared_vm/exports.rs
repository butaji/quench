//! The `http` module object and its `_http_*` internal modules: the classes `http` builds, the
//! members it defines on the module, and what each internal module takes from it.

use super::slots::{Class, Slot, install_intrinsics, set_class, slot};
use super::{Module, function, module};
use crate::modules::js::{Context, Outcome, get};
use quench_runtime::{RootId, RootedError};

/// The class objects `http` exports, each built once and kept as its class root.
struct Exported {
    codes: RootId,
    outgoing: RootId,
    incoming: RootId,
    response: RootId,
    request: RootId,
    agent: RootId,
    server: RootId,
}

/// Builds the `http` builtin the module cache keeps (`module`).
pub(crate) fn build_module(c: &mut Context<'_>) -> Outcome {
    install_intrinsics(c)?;
    let exported = build_classes(c)?;
    let module = c.object_rooted()?;
    define_exports(c, module, &exported)?;
    define_members(c, module)?;
    define_accessors(c, module)?;
    Ok(module)
}

/// Builds `http`'s classes in dependency order, setting each class root as it goes.
fn build_classes(c: &mut Context<'_>) -> Result<Exported, RootedError> {
    let net = crate::host::shared_vm::commonjs::net_module(c)?;
    set_class(c, Class::Net, net)?;
    let codes = crate::modules::http_status_shared_vm::codes(c)?;
    set_class(c, Class::StatusCodes, codes)?;
    let outgoing = super::outgoing::build(c)?;
    set_class(c, Class::OutgoingMessage, outgoing)?;
    let incoming = super::incoming::build(c)?;
    set_class(c, Class::IncomingMessage, incoming)?;
    let response = super::server::build_response(c, outgoing)?;
    set_class(c, Class::ServerResponse, response)?;
    let request = super::client::build(c, outgoing)?;
    set_class(c, Class::ClientRequest, request)?;
    let agent = super::agent::build(c)?;
    set_class(c, Class::Agent, agent)?;
    let server = super::server::build_server(c)?;
    set_class(c, Class::Server, server)?;
    let global_agent = super::agent::global(c, agent)?;
    set_class(c, Class::GlobalAgent, global_agent)?;
    Ok(Exported {
        codes,
        outgoing,
        incoming,
        response,
        request,
        agent,
        server,
    })
}

/// The module's data exports: `_connectionListener`, `METHODS` and the classes.
fn define_exports(
    c: &mut Context<'_>,
    module: RootId,
    exported: &Exported,
) -> Result<(), RootedError> {
    let methods_list = crate::modules::http_protocol::HTTP_METHODS
        .iter()
        .map(|method| c.string_rooted(method))
        .collect::<Vec<_>>();
    let methods_array = c.array_rooted(&methods_list)?;
    let listener = function(c, Module::ConnectionListener, "connectionListener", &[])?;
    let exports = [
        ("_connectionListener", listener),
        ("METHODS", methods_array),
        ("STATUS_CODES", exported.codes),
        ("Agent", exported.agent),
        ("ClientRequest", exported.request),
        ("IncomingMessage", exported.incoming),
        ("OutgoingMessage", exported.outgoing),
        ("Server", exported.server),
        ("ServerResponse", exported.response),
    ];
    for (name, value) in exports {
        let key = c.string_rooted(name);
        c.define_data_property_rooted(module, key, value, true, true, true)?;
    }
    Ok(())
}

/// The module's functions, `createServer`, `get`, `request` and the rest.
fn define_members(c: &mut Context<'_>, module: RootId) -> Result<(), RootedError> {
    for (name, member) in [
        ("createServer", Module::CreateServer),
        ("validateHeaderName", Module::ValidateHeaderName),
        ("validateHeaderValue", Module::ValidateHeaderValue),
        ("get", Module::Get),
        ("request", Module::Request),
        ("setMaxIdleParsers", Module::SetMaxIdleParsers),
    ] {
        let value = function(c, member, name, &[])?;
        let key = c.string_rooted(name);
        c.define_data_property_rooted(module, key, value, true, true, true)?;
    }
    Ok(())
}

/// The module's accessors, `maxHeaderSize` and `globalAgent`.
fn define_accessors(c: &mut Context<'_>, module: RootId) -> Result<(), RootedError> {
    for (name, getter, setter) in [
        ("maxHeaderSize", Module::MaxHeaderSize, None),
        (
            "globalAgent",
            Module::GlobalAgent,
            Some(Module::SetGlobalAgent),
        ),
    ] {
        let get = function(c, getter, "get", &[])?;
        let set = match setter {
            Some(setter) => function(c, setter, "set", &[])?,
            None => c.undefined(),
        };
        let key = c.string_rooted(name);
        let fields = quench_runtime::DescriptorFields {
            get: Some(get),
            set: Some(set),
            enumerable: Some(true),
            configurable: Some(true),
            ..Default::default()
        };
        c.define_property_fields_rooted(module, key, fields)?;
    }
    Ok(())
}

/// The `_http_*` internal modules: each the part of `http` its Node library file defines.
pub(crate) fn internal_module(c: &mut Context<'_>, name: &str) -> Outcome {
    let http = module(c)?;
    let module = c.object_rooted()?;
    for &export in internal_exports(name) {
        let value = get(c, http, export)?;
        c.assign_named_property_rooted(module, export, value)?;
    }
    define_internal_extras(c, module, name)?;
    Ok(module)
}

/// The names each `_http_*` module takes from `http`.
fn internal_exports(name: &str) -> &'static [&'static str] {
    match name {
        "_http_agent" => &["Agent", "globalAgent"],
        "_http_client" => &["ClientRequest"],
        "_http_incoming" => &["IncomingMessage"],
        "_http_outgoing" => &[
            "OutgoingMessage",
            "validateHeaderName",
            "validateHeaderValue",
        ],
        _ => &[
            "STATUS_CODES",
            "Server",
            "ServerResponse",
            "_connectionListener",
        ],
    }
}

/// What an `_http_*` module defines beyond the names it takes from `http`.
fn define_internal_extras(
    c: &mut Context<'_>,
    module: RootId,
    name: &str,
) -> Result<(), RootedError> {
    match name {
        "_http_incoming" => {
            for (export, member) in [
                ("readStart", Module::ReadStart),
                ("readStop", Module::ReadStop),
            ] {
                let value = function(c, member, export, &[])?;
                c.assign_named_property_rooted(module, export, value)?;
            }
        }
        "_http_outgoing" => {
            let mark = slot(c, Slot::HighWaterMark)?;
            c.assign_named_property_rooted(module, "kHighWaterMark", mark)?;
            let unique = slot(c, Slot::UniqueHeaders)?;
            c.assign_named_property_rooted(module, "kUniqueHeaders", unique)?;
        }
        "_http_server" => {
            let interval = slot(c, Slot::ConnectionsCheckingInterval)?;
            c.assign_named_property_rooted(module, "kConnectionsCheckingInterval", interval)?;
            let response = slot(c, Slot::ServerResponseClass)?;
            c.assign_named_property_rooted(module, "kServerResponse", response)?;
            let close = function(c, Module::PreClose, "httpServerPreClose", &[])?;
            c.assign_named_property_rooted(module, "httpServerPreClose", close)?;
        }
        _ => {}
    }
    Ok(())
}
