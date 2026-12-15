//! The outgoing message's header store: name and value validation, the `setHeader` family,
//! `removeHeader`, trailers, and the header members the `Member` dispatch routes here.

use super::*;
use crate::modules::http_protocol::{is_http_token_char, valid_header_unit};
use crate::modules::keys::CRLF;

/// The header mutators: `_storeHeader`, the `setHeader` family, `appendHeader`,
/// `removeHeader`, `addTrailers`, `_renderHeaders` and `_implicitHeader`.
pub(super) fn header_member(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
    member: Member,
) -> Outcome {
    match member {
        Member::RenderHeaders => render_headers(c, this),
        Member::StoreHeader => store_header_member(c, this, args),
        Member::SetHeader => {
            let (name, value) = (arg(c, args, 0), arg(c, args, 1));
            set_header(c, this, name, value)?;
            Ok(this)
        }
        Member::SetHeaders => {
            let headers = arg(c, args, 0);
            set_headers(c, this, headers)
        }
        Member::AppendHeader => {
            let (name, value) = (arg(c, args, 0), arg(c, args, 1));
            append_header(c, this, name, value)
        }
        Member::RemoveHeader => {
            let name = arg(c, args, 0);
            remove_header(c, this, name)?;
            Ok(c.undefined())
        }
        Member::AddTrailers => {
            let headers = arg(c, args, 0);
            add_trailers(c, this, headers)?;
            Ok(c.undefined())
        }
        Member::ImplicitHeader => Err(implicit_header_unimplemented(c)),
        Member::Construct
        | Member::Errored
        | Member::Closed
        | Member::WritableFinished
        | Member::WritableObjectMode
        | Member::WritableLength
        | Member::WritableHighWaterMark
        | Member::WritableCorked
        | Member::Connection
        | Member::SetConnection
        | Member::Cork
        | Member::Uncork
        | Member::SetTimeout
        | Member::Destroy
        | Member::Send
        | Member::WriteRaw
        | Member::GetHeader
        | Member::GetHeaderNames
        | Member::GetRawHeaderNames
        | Member::GetHeaders
        | Member::HasHeader
        | Member::HeadersSent
        | Member::WritableEnded
        | Member::WritableNeedDrain
        | Member::Write
        | Member::End
        | Member::Finish
        | Member::Flush
        | Member::FlushOutput
        | Member::FlushHeaders
        | Member::Pipe
        | Member::OnFinish
        | Member::EmitError
        | Member::UncorkSocket
        | Member::SocketSetTimeout
        | Member::SocketDestroy => header_read_member(c, this, args, member),
    }
}

/// The base message does not implement `_implicitHeader`: the call throws.
fn implicit_header_unimplemented(c: &mut Context<'_>) -> RootedError {
    throw_coded(
        c,
        ErrorClass::Error,
        crate::modules::codes::METHOD_NOT_IMPLEMENTED,
        "The _implicitHeader() method is not implemented",
    )
}

/// `_storeHeader(firstLine, headers)` as the member receives it.
fn store_header_member(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let first_line = arg(c, args, 0);
    let first_line = c.to_string(first_line)?;
    let headers = arg(c, args, 1);
    store_header(c, this, first_line, headers)?;
    Ok(c.undefined())
}

/// The header readers: `getHeader`, `hasHeader`, `getHeaderNames`, `getRawHeaderNames` and
/// `getHeaders`.
fn header_read_member(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
    member: Member,
) -> Outcome {
    match member {
        Member::GetHeader => {
            let name = arg(c, args, 0);
            let key = lower_name(c, name, true)?;
            get_header(c, this, &key)
        }
        Member::HasHeader => {
            let name = arg(c, args, 0);
            let key = lower_name(c, name, true)?;
            let value = get_header(c, this, &key)?;
            Ok(c.boolean(!is_undefined(c, value)))
        }
        Member::GetHeaderNames => header_names(c, this),
        Member::GetRawHeaderNames => raw_header_names(c, this),
        Member::GetHeaders => headers_object(c, this),
        Member::Construct
        | Member::Errored
        | Member::Closed
        | Member::WritableFinished
        | Member::WritableObjectMode
        | Member::WritableLength
        | Member::WritableHighWaterMark
        | Member::WritableCorked
        | Member::Connection
        | Member::SetConnection
        | Member::RenderHeaders
        | Member::Cork
        | Member::Uncork
        | Member::SetTimeout
        | Member::Destroy
        | Member::Send
        | Member::WriteRaw
        | Member::StoreHeader
        | Member::SetHeader
        | Member::SetHeaders
        | Member::AppendHeader
        | Member::RemoveHeader
        | Member::ImplicitHeader
        | Member::HeadersSent
        | Member::WritableEnded
        | Member::WritableNeedDrain
        | Member::Write
        | Member::AddTrailers
        | Member::End
        | Member::Finish
        | Member::Flush
        | Member::FlushOutput
        | Member::FlushHeaders
        | Member::Pipe
        | Member::OnFinish
        | Member::EmitError
        | Member::UncorkSocket
        | Member::SocketSetTimeout
        | Member::SocketDestroy => write_member(c, this, args, member),
    }
}

/// `getHeaderNames()`: the lowercase keys of the header store.
fn header_names(c: &mut Context<'_>, this: RootId) -> Outcome {
    let headers = get_slot(c, this, Slot::OutHeaders)?;
    if is_null(c, headers) {
        return c.array_rooted(&[]);
    }
    let keys = c.enumerable_own_keys_rooted(headers, false, true)?;
    c.array_rooted(&keys)
}

/// `getRawHeaderNames()`: the names as they were set.
fn raw_header_names(c: &mut Context<'_>, this: RootId) -> Outcome {
    let names = header_entries(c, this)?
        .into_iter()
        .map(|(_, name, _)| name)
        .collect::<Vec<_>>();
    c.array_rooted(&names)
}

/// `getHeaders()`: a null-prototype object from each lowercase key to its value.
fn headers_object(c: &mut Context<'_>, this: RootId) -> Outcome {
    let result = c.null_object_rooted()?;
    for (key, _, value) in header_entries(c, this)? {
        c.set_property_rooted(result, key, value, result)?;
    }
    Ok(result)
}

/// `checkIsHttpToken(name)` over a string.
pub(crate) fn is_token(c: &mut Context<'_>, name: RootId) -> Result<bool, RootedError> {
    Ok(c.string_code_units(name)?.is_some_and(|units| {
        !units.is_empty()
            && units
                .iter()
                .all(|&unit| char::from_u32(u32::from(unit)).is_some_and(is_http_token_char))
    }))
}

/// `checkInvalidHeaderChar(value)`: the value as a string holds a byte no field may.
pub(crate) fn has_invalid_header_char(
    c: &mut Context<'_>,
    value: RootId,
) -> Result<bool, RootedError> {
    let units = c.to_string_code_units(value)?;
    Ok(!units.iter().all(|&unit| valid_header_unit(unit, false)))
}

/// `validateHeaderName(name, label)`.
pub(crate) fn validate_header_name(
    c: &mut Context<'_>,
    name: RootId,
    label: RootId,
) -> Result<(), RootedError> {
    if is_token(c, name)? {
        return Ok(());
    }
    let label = if c.truthy_rooted(label)? {
        label
    } else {
        c.string_rooted("Header name")
    };
    let message = format(c, "%s must be a valid HTTP token [\"%s\"]", &[label, name])?;
    Err(throw_coded(
        c,
        ErrorClass::TypeError,
        crate::modules::codes::INVALID_HTTP_TOKEN,
        &message,
    ))
}

/// `validateHeaderValue(name, value)`.
pub(crate) fn validate_header_value(
    c: &mut Context<'_>,
    name: RootId,
    value: RootId,
) -> Result<(), RootedError> {
    if is_undefined(c, value) {
        let message = format(c, "Invalid value \"%s\" for header \"%s\"", &[value, name])?;
        return Err(throw_coded(
            c,
            ErrorClass::TypeError,
            crate::modules::codes::HTTP_INVALID_HEADER_VALUE,
            &message,
        ));
    }
    if has_invalid_header_char(c, value)? {
        let name = c.to_string(name)?;
        return Err(throw_coded(
            c,
            ErrorClass::TypeError,
            crate::modules::codes::INVALID_CHAR,
            &format!("Invalid character in header content [\"{name}\"]"),
        ));
    }
    Ok(())
}

fn headers_sent_error(c: &mut Context<'_>, action: &str) -> RootedError {
    throw_coded(
        c,
        ErrorClass::Error,
        crate::modules::codes::HTTP_HEADERS_SENT,
        &format!("Cannot {action} headers after they are sent to the client"),
    )
}

/// `validateString(name, 'name')`, then the name lowercased.
fn lower_name(c: &mut Context<'_>, name: RootId, validate: bool) -> Result<String, RootedError> {
    if validate && !is_string(c, name) {
        return Err(
            match crate::modules::util_shared_vm::argument_type_error(c, name, "name", "string") {
                Ok(error) | Err(error) => error,
            },
        );
    }
    Ok(c.to_string(name)?.to_lowercase())
}

fn out_headers(c: &mut Context<'_>, message: RootId) -> Result<RootId, RootedError> {
    let headers = get_slot(c, message, Slot::OutHeaders)?;
    if !is_null(c, headers) && !is_undefined(c, headers) {
        return Ok(headers);
    }
    let headers = c.null_object_rooted()?;
    put_slot(c, message, Slot::OutHeaders, headers)?;
    Ok(headers)
}

fn get_header(c: &mut Context<'_>, message: RootId, key: &str) -> Outcome {
    let headers = get_slot(c, message, Slot::OutHeaders)?;
    if is_nullish(c, headers) {
        return Ok(c.undefined());
    }
    let entry = get(c, headers, key)?;
    if is_nullish(c, entry) {
        return Ok(c.undefined());
    }
    get(c, entry, "1")
}

/// The header store's entries: lowercase key, name as set, and value.
pub(super) fn header_entries(
    c: &mut Context<'_>,
    message: RootId,
) -> Result<Vec<(RootId, RootId, RootId)>, RootedError> {
    let headers = get_slot(c, message, Slot::OutHeaders)?;
    if is_nullish(c, headers) {
        return Ok(Vec::new());
    }
    let mut entries = Vec::new();
    for key in c.enumerable_own_keys_rooted(headers, false, true)? {
        let entry = c.get_property_rooted(headers, key)?;
        let name = get(c, entry, "0")?;
        let value = get(c, entry, "1")?;
        entries.push((key, name, value));
    }
    Ok(entries)
}

pub(crate) fn set_header(
    c: &mut Context<'_>,
    this: RootId,
    name: RootId,
    value: RootId,
) -> Result<(), RootedError> {
    if truthy_member(c, this, "_header")? {
        return Err(headers_sent_error(c, "set"));
    }
    let undefined = c.undefined();
    validate_header_name(c, name, undefined)?;
    validate_header_value(c, name, value)?;
    let headers = out_headers(c, this)?;
    let key = c.to_string(name)?.to_lowercase();
    let entry = c.array_rooted(&[name, value])?;
    put(c, headers, &key, entry)
}

/// Whether `headers` is a non-array value with `keys` and `get` methods: a `Headers` or `Map`.
fn is_header_map(c: &mut Context<'_>, headers: RootId) -> Result<bool, RootedError> {
    Ok(
        c.truthy_rooted(headers)? && !c.is_array_rooted(headers)? && {
            let keys = get(c, headers, "keys")?;
            let getter = get(c, headers, "get")?;
            c.is_callable_rooted(keys)? && c.is_callable_rooted(getter)?
        },
    )
}

fn headers_argument_error(c: &mut Context<'_>, headers: RootId) -> RootedError {
    match crate::modules::util_shared_vm::argument_type_error_with_expected(
        c,
        headers,
        "headers",
        "an instance of Headers or Map",
    ) {
        Ok(error) | Err(error) => error,
    }
}

fn set_headers(c: &mut Context<'_>, this: RootId, headers: RootId) -> Outcome {
    if truthy_member(c, this, "_header")? {
        return Err(headers_sent_error(c, "set"));
    }
    if !is_header_map(c, headers)? {
        return Err(headers_argument_error(c, headers));
    }
    let global = c.global_root()?;
    let array = get(c, global, "Array")?;
    let entries = call_method(c, array, "from", &[headers])?;
    let mut cookies = Vec::new();
    for entry in c.array_like_values_rooted(entries)? {
        let key = get(c, entry, "0")?;
        let value = get(c, entry, "1")?;
        if c.string_text(key)?.as_deref() == Some("set-cookie") {
            if c.is_array_rooted(value)? {
                cookies.extend(c.array_like_values_rooted(value)?);
            } else {
                cookies.push(value);
            }
            continue;
        }
        set_header(c, this, key, value)?;
    }
    if !cookies.is_empty() {
        let name = c.string_rooted("set-cookie");
        let value = c.array_rooted(&cookies)?;
        set_header(c, this, name, value)?;
    }
    Ok(this)
}

fn append_header(c: &mut Context<'_>, this: RootId, name: RootId, value: RootId) -> Outcome {
    if truthy_member(c, this, "_header")? {
        return Err(headers_sent_error(c, "append"));
    }
    let undefined = c.undefined();
    validate_header_name(c, name, undefined)?;
    validate_header_value(c, name, value)?;
    let key = c.to_string(name)?.to_lowercase();
    let headers = get_slot(c, this, Slot::OutHeaders)?;
    let existing = if is_nullish(c, headers) {
        c.undefined()
    } else {
        get(c, headers, &key)?
    };
    if !c.truthy_rooted(existing)? {
        set_header(c, this, name, value)?;
        return Ok(this);
    }
    let mut current = get(c, existing, "1")?;
    if !c.is_array_rooted(current)? {
        current = c.array_rooted(&[current])?;
        put(c, existing, "1", current)?;
    }
    let added = if c.is_array_rooted(value)? {
        c.array_like_values_rooted(value)?
    } else {
        vec![value]
    };
    for value in added {
        call_method(c, current, "push", &[value])?;
    }
    Ok(this)
}

fn remove_header(c: &mut Context<'_>, this: RootId, name: RootId) -> Result<(), RootedError> {
    let key = lower_name(c, name, true)?;
    if truthy_member(c, this, "_header")? {
        return Err(headers_sent_error(c, "remove"));
    }
    match key.as_str() {
        "connection" => put_bool(c, this, "_removedConnection", true)?,
        "content-length" => put_bool(c, this, "_removedContLen", true)?,
        "transfer-encoding" => put_bool(c, this, "_removedTE", true)?,
        "date" => put_bool(c, this, "sendDate", false)?,
        _ => {}
    }
    let headers = get_slot(c, this, Slot::OutHeaders)?;
    if !is_nullish(c, headers) {
        let key = c.string_rooted(&key);
        c.delete_property_rooted(headers, key)?;
    }
    Ok(())
}

fn render_headers(c: &mut Context<'_>, this: RootId) -> Outcome {
    if truthy_member(c, this, "_header")? {
        return Err(headers_sent_error(c, "render"));
    }
    let result = c.object_rooted()?;
    for (_, name, value) in header_entries(c, this)? {
        c.set_property_rooted(result, name, value, result)?;
    }
    Ok(result)
}

fn add_trailers(c: &mut Context<'_>, this: RootId, headers: RootId) -> Result<(), RootedError> {
    let mut trailer = String::new();
    let is_array = c.is_array_rooted(headers)?;
    let label = c.string_rooted("Trailer name");
    for key in c.enumerable_own_keys_rooted(headers, false, true)? {
        let entry = c.get_property_rooted(headers, key)?;
        let (field, value) = if is_array {
            (get(c, entry, "0")?, get(c, entry, "1")?)
        } else {
            (key, entry)
        };
        validate_header_name(c, field, label)?;
        let field_text = c.to_string(field)?;
        let values = if c.is_array_rooted(value)? {
            let values = c.array_like_values_rooted(value)?;
            if values.len() > 1 {
                values
            } else {
                vec![joined(c, value, "; ")?]
            }
        } else {
            vec![value]
        };
        for value in values {
            if has_invalid_header_char(c, value)? {
                return Err(throw_coded(
                    c,
                    ErrorClass::TypeError,
                    crate::modules::codes::INVALID_CHAR,
                    &format!("Invalid character in trailer content [\"{field_text}\"]"),
                ));
            }
            let value = c.to_string(value)?;
            trailer.push_str(&format!("{field_text}: {value}{CRLF}"));
        }
    }
    let trailer = c.string_rooted(&trailer);
    put(c, this, "_trailer", trailer)
}

pub(super) fn joined(c: &mut Context<'_>, array: RootId, separator: &str) -> Outcome {
    let separator = c.string_rooted(separator);
    call_method(c, array, "join", &[separator])
}
