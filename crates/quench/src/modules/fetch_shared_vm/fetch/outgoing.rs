//! The request side of a fetch over Node's `http` and `https` clients: the headers it sends
//! and the request body written from its stream.

use super::*;

/// The headers undici adds to a request that lacks them, in its order.
const DEFAULT_HEADERS: [(&str, &str); 5] = [
    ("accept", "*/*"),
    ("accept-language", "*"),
    ("sec-fetch-mode", "cors"),
    ("user-agent", "node"),
    ("accept-encoding", "gzip, deflate"),
];

/// Issues the request for the current URL through `http` or `https`.
pub(super) fn http_fetch(
    c: &mut Context<'_>,
    state: RootId,
    url: &url::Url,
) -> Result<(), RootedError> {
    let module = if url.scheme() == "https" {
        crate::host::shared_vm::commonjs::https_module(c)?
    } else {
        crate::host::shared_vm::commonjs::http_module(c)?
    };
    let body = get(c, state, BODY)?;
    let entries = outgoing_headers(c, state, body)?;
    let header_object = c.object_rooted()?;
    for (name, value) in entries {
        let value = c.string_rooted(&value);
        put(c, header_object, &name, value)?;
    }
    let method = get(c, state, METHOD)?;
    let options = literal(c, &["method", "headers"], &[method, header_object])?;
    let href = c.string_rooted(url.as_str());
    let on_response = function(c, Member::OnResponse, "", &[state])?;
    let client = call_method(c, module, "request", &[href, options, on_response])?;
    put(c, state, CLIENT, client)?;
    let on_error = function(c, Member::OnError, "", &[state])?;
    let event = c.string_rooted("error");
    call_method(c, client, "on", &[event, on_error])?;
    if is_nullish(c, body) {
        return call_method(c, client, "end", &[]).map(drop);
    }
    let stream = get(c, body, body::field::STREAM)?;
    let stream = slots(c, stream)?;
    let reader = readable::default_reader(c, stream)?;
    let reader = slots(c, reader)?;
    put(c, state, SOURCE, reader)?;
    write_next(c, state)
}

/// The headers a request sends: its own, then the defaults it lacks, then a `content-length`
/// for a body of known length.
fn outgoing_headers(
    c: &mut Context<'_>,
    state: RootId,
    body: RootId,
) -> Result<Vec<(String, String)>, RootedError> {
    let headers_state = get(c, state, HEADERS)?;
    let mut entries = headers::raw_entries(c, headers_state)?;
    for (name, value) in DEFAULT_HEADERS {
        if !entries
            .iter()
            .any(|(existing, _)| existing.eq_ignore_ascii_case(name))
        {
            entries.push((name.to_owned(), value.to_owned()));
        }
    }
    if !is_nullish(c, body) {
        let length = get(c, body, body::field::LENGTH)?;
        if !is_undefined(c, length)
            && !entries
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case("content-length"))
        {
            let length = c.to_number(length)?;
            entries.push(("content-length".to_owned(), (length as u64).to_string()));
        }
    }
    Ok(entries)
}

pub(super) fn write_next(c: &mut Context<'_>, state: RootId) -> Result<(), RootedError> {
    let reader = get(c, state, SOURCE)?;
    let chunk = function(c, Member::BodyChunk, "", &[state])?;
    let close = function(c, Member::BodyClose, "", &[state])?;
    let error = function(c, Member::BodyError, "", &[state])?;
    readable::read_with(c, reader, chunk, close, error)
}
