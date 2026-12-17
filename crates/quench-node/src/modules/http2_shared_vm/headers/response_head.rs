//! Response heads (`prepareResponseHeadersObject` and `prepareResponseHeaders`): the status
//! a response carries, its date and never-index names, and the fields to send.

use super::*;
use crate::modules::fetch_shared_vm::response::STATUS_RANGE;
use crate::modules::http2_shared_vm::{assert_is_object, number_text, throw};
use crate::modules::js::{is_null, is_nullish, put};
use crate::modules::node_errors_shared_vm::{ensure, ensure_built};

/// A response head: the headers object or array as sent, its fields and status.
pub(in crate::modules::http2_shared_vm) struct ResponseHead {
    pub(in crate::modules::http2_shared_vm) headers: RootId,
    pub(in crate::modules::http2_shared_vm) fields: Vec<Field>,
    pub(in crate::modules::http2_shared_vm) status: f64,
}

fn send_date(c: &mut Context<'_>, options: RootId) -> Result<bool, RootedError> {
    let send_date = get(c, options, "sendDate")?;
    Ok(is_nullish(c, send_date) || c.truthy_rooted(send_date)?)
}

/// `prepareResponseHeadersObject(headers, options)`.
pub(in crate::modules::http2_shared_vm) fn response_object(
    c: &mut Context<'_>,
    given: RootId,
    options: RootId,
) -> Result<(RootId, f64), RootedError> {
    assert_is_object(c, given, "headers", "Object,Array")?;
    let headers = c.null_object_rooted()?;
    if !is_undefined(c, given) && !is_null(c, given) {
        for key in c.enumerable_own_keys_rooted(given, false, true)? {
            let value = c.get_property_rooted(given, key)?;
            c.set_property_rooted(headers, key, value, headers)?;
        }
        let key = class(c, Class::SensitiveHeaders)?;
        let sensitive = c.get_property_rooted(given, key)?;
        c.set_property_rooted(headers, key, sensitive, headers)?;
    }
    let status = get(c, headers, STATUS)?;
    let status = f64::from(c.to_number(status)? as i32);
    let status = if status == 0.0 { STATUS_OK } else { status };
    let status_value = c.number(status);
    put(c, headers, STATUS, status_value)?;
    if send_date(c, options)? {
        let date = get(c, headers, DATE)?;
        if is_nullish(c, date) {
            let date = c.string_rooted(&crate::modules::http_protocol::utc_date());
            put(c, headers, DATE, date)?;
        }
    }
    validate_response(c, headers, status)?;
    Ok((headers, status))
}

fn response_array(
    c: &mut Context<'_>,
    headers: RootId,
    options: RootId,
) -> Result<f64, RootedError> {
    let values = c.array_like_values_rooted(headers)?;
    let mut status = 0.0;
    let mut date_set = false;
    for pair in values.chunks(PAIR) {
        let name = c.to_string_code_units(pair[0])?;
        match lower(&name).as_str() {
            STATUS => {
                let value = pair.get(1).copied().unwrap_or_else(|| c.undefined());
                status = f64::from(c.to_number(value)? as i32);
            }
            DATE => date_set = true,
            _ => {}
        }
    }
    if status == 0.0 {
        status = STATUS_OK;
        let name = c.string_rooted(STATUS);
        let value = c.number(status);
        call_method(c, headers, "unshift", &[name, value])?;
    }
    if !date_set && send_date(c, options)? {
        let name = c.string_rooted(DATE);
        let value = c.string_rooted(&crate::modules::http_protocol::utc_date());
        call_method(c, headers, "push", &[name, value])?;
    }
    validate_response(c, headers, status)?;
    Ok(status)
}

fn validate_response(c: &mut Context<'_>, headers: RootId, status: f64) -> Result<(), RootedError> {
    ensure(STATUS_RANGE.contains(&status), || {
        throw(c, Fault::StatusInvalid, &[&number_text(status)])
    })?;
    let key = class(c, Class::SensitiveHeaders)?;
    let never_index = c.get_property_rooted(headers, key)?;
    ensure_built(
        !(!is_undefined(c, never_index) && !c.is_array_rooted(never_index)?),
        || {
            crate::modules::util_shared_vm::argument_value_error(
                c,
                never_index,
                "headers[http2.neverIndex]",
                "is invalid",
            )
        },
    )?;
    Ok(())
}

/// `prepareResponseHeaders(stream, headers, options)`.
pub(in crate::modules::http2_shared_vm) fn response(
    c: &mut Context<'_>,
    given: RootId,
    options: RootId,
    strict: bool,
) -> Result<ResponseHead, RootedError> {
    let (headers, status) = if c.is_array_rooted(given)? {
        (given, response_array(c, given, options)?)
    } else {
        response_object(c, given, options)?
    };
    let fields = fields(c, headers, Pseudo::Response, strict)?;
    Ok(ResponseHead {
        headers,
        fields,
        status,
    })
}
