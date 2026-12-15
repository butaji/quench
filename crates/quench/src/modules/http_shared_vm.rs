//! Node's `http` (lib/http.js and its `_http_*` modules): `OutgoingMessage`,
//! `IncomingMessage`, `ServerResponse`, `Server`, `ClientRequest` and `Agent` over any
//! `net`/`tls` socket, with the HTTP/1 framing read by the Rust parser (`parser`).

#[path = "http_shared_vm/exports.rs"]
mod exports;
#[path = "http_shared_vm/slots.rs"]
mod slots;

pub(crate) mod agent;
pub(crate) mod client;
pub(crate) mod incoming;
pub(crate) mod outgoing;
pub(crate) mod parser;
mod parsing;
pub(crate) mod server;
mod state;

pub(crate) use crate::modules::host_members::{
    accessors, captured, constructor, current, function, members, methods,
};
pub(crate) use exports::{build_module, internal_module};
pub(crate) use slots::{class, set_class, slot, Class, Intrinsics, Slot};
pub(crate) use state::State;

use crate::modules::js::{
    arg, call_method, get, is_nullish, is_undefined, node_state, Context, Outcome,
};
use crate::modules::node_errors_shared_vm::codes::Code;
use crate::modules::node_errors_shared_vm::{plain_text_coded, Plain};
use quench_runtime::{RootId, RootedError};

/// `Number.MAX_SAFE_INTEGER`, the bound of Node's integer option validation.
pub(crate) use quench_runtime::units::MAX_SAFE_INTEGER;

pub(crate) use crate::modules::js::{get_slot, put_slot};

#[derive(Clone, Copy)]
pub(crate) enum ErrorClass {
    Error,
    TypeError,
    RangeError,
}

/// A Node error of `class` with `code` and `message`, not thrown.
pub(crate) fn coded(c: &mut Context<'_>, class: ErrorClass, code: Code, message: &str) -> Outcome {
    let error = match class {
        ErrorClass::Error => c.error_rooted(message)?,
        ErrorClass::TypeError => c.type_error_rooted(message)?,
        ErrorClass::RangeError => c.range_error_rooted(message)?,
    };
    match class {
        ErrorClass::Error => crate::modules::node_errors_shared_vm::decorate_error(c, error, code)?,
        ErrorClass::TypeError => {
            crate::modules::node_errors_shared_vm::decorate_type_error(c, error, code)?
        }
        ErrorClass::RangeError => {
            crate::modules::node_errors_shared_vm::decorate_range_error(c, error, code)?
        }
    }
    Ok(error)
}

pub(crate) fn throw_coded(
    c: &mut Context<'_>,
    class: ErrorClass,
    code: Code,
    message: &str,
) -> RootedError {
    match coded(c, class, code, message) {
        Ok(error) => c.throw(error),
        Err(error) => error,
    }
}

/// `util.format(template, ...values)`, as Node's error messages format their arguments.
pub(crate) fn format(
    c: &mut Context<'_>,
    template: &str,
    values: &[RootId],
) -> Result<String, RootedError> {
    let formatters = crate::modules::util_shared_vm::internal_formatters(c)?;
    let template = c.string_rooted(template);
    let mut arguments = vec![template];
    arguments.extend_from_slice(values);
    let message = call_method(c, formatters, "format", &arguments)?;
    c.to_string(message)
}

/// Node's `ConnResetException(message)`: an `Error` with code `ECONNRESET`.
pub(crate) fn connection_reset(c: &mut Context<'_>, message: &str) -> Outcome {
    let error = plain_text_coded(c, Plain::Error, "ECONNRESET", message)?;
    Ok(error)
}

/// `util.inspect(value)`, as `ERR_INVALID_ARG_VALUE` shows what it received.
pub(crate) fn inspect(c: &mut Context<'_>, value: RootId) -> Result<String, RootedError> {
    let inspect = crate::modules::util_shared_vm::internal_inspect(c)?;
    let undefined = c.undefined();
    let shown = c.call_rooted(inspect, undefined, &[value])?;
    c.to_string(shown)
}

/// `Buffer.byteLength(chunk, encoding)` of a string or byte view.
pub(crate) fn byte_length(
    c: &mut Context<'_>,
    chunk: RootId,
    encoding: RootId,
) -> Result<f64, RootedError> {
    if let Some(length) = c.with_buffer_bytes_rooted(chunk, <[u8]>::len) {
        return Ok(length as f64);
    }
    let global = c.global_root()?;
    let buffer = get(c, global, "Buffer")?;
    let length = call_method(c, buffer, "byteLength", &[chunk, encoding])?;
    c.to_number(length)
}

pub(crate) fn module(c: &mut Context<'_>) -> Outcome {
    crate::host::shared_vm::commonjs::http_module(c)
}

members!(
    Module,
    "httpModule",
    [
        ConnectionListener,
        CreateServer,
        ValidateHeaderName,
        ValidateHeaderValue,
        Get,
        Request,
        SetMaxIdleParsers,
        MaxHeaderSize,
        GlobalAgent,
        SetGlobalAgent,
        ReadStart,
        ReadStop,
        PreClose,
        CheckInvalidHeaderChar,
        CheckIsHttpToken,
        FreeParser,
        IsLenient,
        PrepareError,
    ]
);

pub(crate) fn module_member(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    match current::<Module>(c)? {
        member @ (Module::ConnectionListener
        | Module::CreateServer
        | Module::Get
        | Module::Request
        | Module::ReadStart
        | Module::ReadStop
        | Module::PreClose) => entry_member(c, member, this, args),
        member @ (Module::ValidateHeaderName
        | Module::ValidateHeaderValue
        | Module::CheckInvalidHeaderChar
        | Module::CheckIsHttpToken) => header_member(c, member, args),
        member @ (Module::FreeParser | Module::IsLenient | Module::PrepareError) => {
            parser_member(c, member, args)
        }
        member @ (Module::SetMaxIdleParsers
        | Module::MaxHeaderSize
        | Module::GlobalAgent
        | Module::SetGlobalAgent) => setting_member(c, member, args),
    }
}

/// The module functions that serve connections, requests and the socket reads.
fn entry_member(c: &mut Context<'_>, member: Module, this: RootId, args: &[RootId]) -> Outcome {
    match member {
        Module::ConnectionListener => server::connection_listener(c, this, args),
        Module::CreateServer => server::create_server(c, this, args),
        Module::Get => client::get_request(c, args),
        Module::Request => client::request(c, args),
        Module::ReadStart => {
            let value = arg(c, args, 0);
            incoming::read_start(c, value)?;
            Ok(c.undefined())
        }
        Module::ReadStop => {
            let socket = arg(c, args, 0);
            if !is_nullish(c, socket) {
                call_method(c, socket, "pause", &[])?;
            }
            Ok(c.undefined())
        }
        Module::PreClose => {
            let value = arg(c, args, 0);
            server::pre_close(c, value)?;
            Ok(c.undefined())
        }
        Module::ValidateHeaderName
        | Module::ValidateHeaderValue
        | Module::SetMaxIdleParsers
        | Module::MaxHeaderSize
        | Module::GlobalAgent
        | Module::SetGlobalAgent
        | Module::CheckInvalidHeaderChar
        | Module::CheckIsHttpToken
        | Module::FreeParser
        | Module::IsLenient
        | Module::PrepareError => unreachable!("only the entry members route to entry_member"),
    }
}

/// The module functions that validate header names, values and tokens.
fn header_member(c: &mut Context<'_>, member: Module, args: &[RootId]) -> Outcome {
    match member {
        Module::ValidateHeaderName => {
            let [name, label] = arguments(c, args);
            outgoing::validate_header_name(c, name, label)?;
            Ok(c.undefined())
        }
        Module::ValidateHeaderValue => {
            let [name, value] = arguments(c, args);
            outgoing::validate_header_value(c, name, value)?;
            Ok(c.undefined())
        }
        Module::CheckInvalidHeaderChar => {
            let [name] = arguments(c, args);
            let invalid = outgoing::has_invalid_header_char(c, name)?;
            Ok(c.boolean(invalid))
        }
        Module::CheckIsHttpToken => {
            let [name] = arguments(c, args);
            let token = outgoing::is_token(c, name)?;
            Ok(c.boolean(token))
        }
        Module::ConnectionListener
        | Module::CreateServer
        | Module::Get
        | Module::Request
        | Module::SetMaxIdleParsers
        | Module::MaxHeaderSize
        | Module::GlobalAgent
        | Module::SetGlobalAgent
        | Module::ReadStart
        | Module::ReadStop
        | Module::PreClose
        | Module::FreeParser
        | Module::IsLenient
        | Module::PrepareError => unreachable!("only the header members route to header_member"),
    }
}

/// The module functions that manage the parser of a connection and its errors.
fn parser_member(c: &mut Context<'_>, member: Module, args: &[RootId]) -> Outcome {
    match member {
        Module::FreeParser => {
            let [parser, request, socket] = arguments(c, args);
            let request = if is_nullish(c, request) {
                None
            } else {
                Some(request)
            };
            parsing::free(c, parser, request, socket)?;
            Ok(c.undefined())
        }
        Module::IsLenient => {
            let lenient = node_state(c)
                .borrow()
                .config
                .cli
                .enabled(parsing::INSECURE_PARSER_FLAG);
            Ok(c.boolean(lenient))
        }
        Module::PrepareError => {
            let [error, _, raw] = arguments(c, args);
            c.assign_named_property_rooted(error, "rawPacket", raw)?;
            Ok(c.undefined())
        }
        Module::ConnectionListener
        | Module::CreateServer
        | Module::ValidateHeaderName
        | Module::ValidateHeaderValue
        | Module::Get
        | Module::Request
        | Module::SetMaxIdleParsers
        | Module::MaxHeaderSize
        | Module::GlobalAgent
        | Module::SetGlobalAgent
        | Module::ReadStart
        | Module::ReadStop
        | Module::PreClose
        | Module::CheckInvalidHeaderChar
        | Module::CheckIsHttpToken => unreachable!("only the parser members route to parser_member"),
    }
}

/// The first `N` arguments of a call, `undefined` where the call gave fewer.
fn arguments<const N: usize>(c: &mut Context<'_>, args: &[RootId]) -> [RootId; N] {
    let undefined = c.undefined();
    std::array::from_fn(|index| args.get(index).copied().unwrap_or(undefined))
}

/// The module's settings: the parser cap, the header size and the global agent.
fn setting_member(c: &mut Context<'_>, member: Module, args: &[RootId]) -> Outcome {
    match member {
        Module::SetMaxIdleParsers => {
            let max = arg(c, args, 0);
            let maximum = c.number(f64::from(i32::MAX));
            crate::modules::util_shared_vm::validate_integer(c, max, "max", 1.0, maximum)?;
            Ok(c.undefined())
        }
        Module::MaxHeaderSize => {
            let size = max_header_size(c);
            Ok(c.number(size))
        }
        Module::GlobalAgent => class(c, Class::GlobalAgent),
        Module::SetGlobalAgent => {
            let value = arg(c, args, 0);
            set_class(c, Class::GlobalAgent, value)?;
            Ok(c.undefined())
        }
        Module::ConnectionListener
        | Module::CreateServer
        | Module::ValidateHeaderName
        | Module::ValidateHeaderValue
        | Module::Get
        | Module::Request
        | Module::ReadStart
        | Module::ReadStop
        | Module::PreClose
        | Module::CheckInvalidHeaderChar
        | Module::CheckIsHttpToken
        | Module::FreeParser
        | Module::IsLenient
        | Module::PrepareError => unreachable!("only the settings members route to setting_member"),
    }
}

/// `http._connectionListener`, as `https.Server` serves its secure connections with it.
pub(crate) fn connection_listener_function(c: &mut Context<'_>) -> Outcome {
    let http = module(c)?;
    get(c, http, "_connectionListener")
}

/// `_http_common`'s functions and `kIncomingMessage`.
pub(crate) fn common_members(c: &mut Context<'_>, target: RootId) -> Result<(), RootedError> {
    module(c)?;
    for (name, member) in [
        ("_checkInvalidHeaderChar", Module::CheckInvalidHeaderChar),
        ("_checkIsHttpToken", Module::CheckIsHttpToken),
        ("freeParser", Module::FreeParser),
        ("isLenient", Module::IsLenient),
        ("prepareError", Module::PrepareError),
    ] {
        let value = function(c, member, name, &[])?;
        c.assign_named_property_rooted(target, name, value)?;
    }
    let incoming = slot(c, Slot::IncomingMessageClass)?;
    c.assign_named_property_rooted(target, "kIncomingMessage", incoming)
}

/// The `maxHeaderSize` option as given, undefined included; a defined value must be an integer
/// in `[0, MAX_SAFE_INTEGER]`.
pub(in crate::modules) fn validated_max_header_size(
    c: &mut Context<'_>,
    options: RootId,
) -> Result<RootId, RootedError> {
    let value = get(c, options, "maxHeaderSize")?;
    if !is_undefined(c, value) {
        crate::modules::util_shared_vm::validate_integer_in(
            c,
            value,
            "maxHeaderSize",
            0.0,
            MAX_SAFE_INTEGER,
        )?;
    }
    Ok(value)
}

/// The default `maxHeaderSize`: `--max-http-header-size`, else 16 KiB.
pub(crate) fn max_header_size(c: &mut Context<'_>) -> f64 {
    const DEFAULT_MAX_HEADER_SIZE: f64 = 16.0 * 1024.0;
    node_state(c)
        .borrow()
        .config
        .cli
        .string_value("--max-http-header-size")
        .and_then(|value| value.parse::<f64>().ok())
        .unwrap_or(DEFAULT_MAX_HEADER_SIZE)
}
