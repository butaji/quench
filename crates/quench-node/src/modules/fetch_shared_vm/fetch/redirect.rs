//! Redirects: the URL a response's `location` names, and following it with the method and
//! body that the status keeps or drops.

use super::*;

/// The most redirects a fetch follows (the Fetch standard's limit).
const MAX_REDIRECTS: usize = 20;
/// The headers a redirect that drops the body drops with it.
const BODY_HEADERS: [&str; 4] = [
    "content-encoding",
    "content-language",
    "content-location",
    "content-type",
];
const SEE_OTHER: u16 = 303;
const MOVED: [u16; 2] = [301, 302];

/// Answers a redirect response: follows it, or fails the fetch. `false` when the response is
/// delivered as it is.
pub(super) fn answer(
    c: &mut Context<'_>,
    state: RootId,
    status: u16,
    message: RootId,
) -> Result<bool, RootedError> {
    match redirect_target(c, state, status, message)? {
        Some(Ok(next)) => {
            call_method(c, message, "resume", &[])?;
            follow(c, state, status, next)?;
        }
        Some(Err(error)) => {
            call_method(c, message, "resume", &[])?;
            fail(c, state, error)?;
        }
        None => return Ok(false),
    }
    Ok(true)
}

/// The redirect a response asks for: the next URL, or `None` to deliver it as is.
fn redirect_target(
    c: &mut Context<'_>,
    state: RootId,
    status: u16,
    message: RootId,
) -> Result<Option<Result<String, RootId>>, RootedError> {
    if !REDIRECT_STATUSES.contains(&status) {
        return Ok(None);
    }
    let response_headers = get(c, message, "headers")?;
    let location = get(c, response_headers, "location")?;
    if is_undefined(c, location) {
        return Ok(None);
    }
    let mode = get(c, state, REDIRECT)?;
    let mode = c.to_string(mode)?;
    match mode.as_str() {
        "manual" => return Ok(None),
        "error" => return Ok(Some(Err(network_error_because(c, "unexpected redirect")?))),
        _ => {}
    }
    Ok(Some(redirect_url(c, state, location)?))
}

/// The URL `location` resolves to against the current URL, or the network error that fails
/// the redirect.
fn redirect_url(
    c: &mut Context<'_>,
    state: RootId,
    location: RootId,
) -> Result<Result<String, RootId>, RootedError> {
    let base = current_url(c, state)?;
    let location = c.to_string(location)?;
    let Some(next) = url::Url::parse(&base)
        .ok()
        .and_then(|base| base.join(&location).ok())
    else {
        return Ok(Err(network_error_because(c, "invalid redirect location")?));
    };
    let urls = get(c, state, URLS)?;
    if c.array_like_values_rooted(urls)?.len() > MAX_REDIRECTS {
        return Ok(Err(network_error_because(c, "redirect count exceeded")?));
    }
    Ok(Ok(next.into()))
}

/// Follows a redirect to `next`: the method and body as the status says.
fn follow(
    c: &mut Context<'_>,
    state: RootId,
    status: u16,
    next: String,
) -> Result<(), RootedError> {
    let method = get(c, state, METHOD)?;
    let method = c.to_string(method)?;
    let to_get = (MOVED.contains(&status) && method == "POST")
        || (status == SEE_OTHER && method != "GET" && method != "HEAD");
    let body = get(c, state, BODY)?;
    if to_get {
        let get_method = c.string_rooted("GET");
        put(c, state, METHOD, get_method)?;
        let null = c.null();
        put(c, state, BODY, null)?;
        let headers_state = get(c, state, HEADERS)?;
        for name in BODY_HEADERS {
            headers::delete_raw(c, headers_state, name)?;
        }
    } else if !is_nullish(c, body) {
        let source = get(c, body, body::field::SOURCE)?;
        if is_undefined(c, source) {
            let error = network_error_because(c, "Cannot follow a redirect with a streamed body")?;
            return fail(c, state, error);
        }
        let bytes = c.view_bytes_rooted(source).unwrap_or_default();
        let fresh = body::from_bytes(c, bytes)?;
        put(c, state, BODY, fresh)?;
    }
    let urls = get(c, state, URLS)?;
    let mut list = c.array_like_values_rooted(urls)?;
    list.push(c.string_rooted(&next));
    let urls = c.array_rooted(&list)?;
    put(c, state, URLS, urls)?;
    start(c, state)
}
