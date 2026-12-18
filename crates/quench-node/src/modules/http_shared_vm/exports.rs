//! The `http` module object and its `_http_*` internal modules: the classes `http` builds, the
//! members it defines on the module, and what each internal module takes from it.

use crate::modules::host_members::define_value;
use crate::modules::event_target_shared_vm::{
    Accessor, AccessorName, Attrs, Key, Member, MethodData, install_members,
};
use crate::modules::host_members::Members;
use super::slots::{install_intrinsics, set_class, slot, Class, Slot};
use super::{function, module, Module};
use crate::modules::js::{get, Context, Outcome};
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
        define_value(c, module, name, value, Attrs::ENUMERABLE)?;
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
        define_value(c, module, name, value, Attrs::ENUMERABLE)?;
    }
    Ok(())
}

/// The module's accessors, `maxHeaderSize` and `globalAgent`.
fn define_accessors(c: &mut Context<'_>, module: RootId) -> Result<(), RootedError> {
    let accessors: Vec<Member> = [
        ("maxHeaderSize", Module::MaxHeaderSize, None),
        (
            "globalAgent",
            Module::GlobalAgent,
            Some(Module::SetGlobalAgent),
        ),
    ]
    .into_iter()
    .map(|(name, getter, setter)| {
        Member::Accessor(Accessor {
            key: Key::Name(name),
            getter: Module::OPERATION,
            setter: setter.map(|_| Module::OPERATION),
            getter_data: MethodData::Members(getter.index()),
            setter_data: setter.map_or(MethodData::Plain, |setter| {
                MethodData::Members(setter.index())
            }),
            naming: AccessorName::Bare,
        })
    })
    .collect();
    install_members(c, module, &accessors, Attrs::ENUMERABLE, &[])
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
            c.assign_named_property_rooted(module, quench_runtime::static_name!("kHighWaterMark"), mark)?;
            let unique = slot(c, Slot::UniqueHeaders)?;
            c.assign_named_property_rooted(module, quench_runtime::static_name!("kUniqueHeaders"), unique)?;
        }
        "_http_server" => {
            let interval = slot(c, Slot::ConnectionsCheckingInterval)?;
            c.assign_named_property_rooted(module, quench_runtime::static_name!("kConnectionsCheckingInterval"), interval)?;
            let response = slot(c, Slot::ServerResponseClass)?;
            c.assign_named_property_rooted(module, quench_runtime::static_name!("kServerResponse"), response)?;
            let close = function(c, Module::PreClose, "httpServerPreClose", &[])?;
            c.assign_named_property_rooted(module, quench_runtime::static_name!("httpServerPreClose"), close)?;
        }
        _ => {}
    }
    Ok(())
}
