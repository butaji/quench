//! The `Response.json` and `Response.redirect` statics: responses built from a value or a URL.

use super::super::usv_string;
use super::*;

/// `Response.json(data, init)`: a JSON body with its content type.
pub(super) fn static_json(c: &mut Context<'_>, args: &[RootId]) -> Outcome {
    super::super::required(c, args, 1, "Response.json")?;
    let (data, init) = (arg(c, args, 0), arg(c, args, 1));
    let text = c.stringify_json_rooted(data)?;
    if is_undefined(c, text) {
        return Err(type_error(c, "Value is not JSON serializable"));
    }
    let text = c.to_string(text)?;
    let extracted = body::from_bytes(c, text.into_bytes())?;
    let null = c.null();
    let (object, state) = create(
        c,
        DEFAULT_TYPE,
        DEFAULT_STATUS,
        "",
        Guard::Response,
        null,
        &[],
    )?;
    apply_init(
        c,
        state,
        init,
        Some((extracted, Some(JSON_TYPE.to_owned()))),
    )?;
    Ok(object)
}

/// `Response.redirect(url, status)`: a redirect with a `location` header.
pub(super) fn static_redirect(c: &mut Context<'_>, args: &[RootId]) -> Outcome {
    super::super::required(c, args, 1, "Response.redirect")?;
    let (target, status) = (arg(c, args, 0), arg(c, args, 1));
    let text = usv_string(c, target)?;
    let Ok(parsed) = url::Url::parse(&text) else {
        return Err(type_error(c, &format!("Failed to parse URL from {text}")));
    };
    let status = if is_undefined(c, status) {
        DEFAULT_REDIRECT_STATUS
    } else {
        c.to_number(status)?
            .trunc()
            .rem_euclid(UNSIGNED_SHORT_MODULUS)
    };
    if !REDIRECT_STATUSES.contains(&(status as u16)) {
        let error = c.range_error_rooted(&format!("Invalid status code {status}"))?;
        return Err(c.throw(error));
    }
    let null = c.null();
    let (object, state) = create(c, DEFAULT_TYPE, status, "", Guard::Immutable, null, &[])?;
    let headers_state = get(c, state, HEADERS_STATE)?;
    headers::append_raw(c, headers_state, "location", parsed.as_str())?;
    Ok(object)
}
