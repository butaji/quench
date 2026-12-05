//! A fetch of a `data:` or `blob:` URL: the resolved response is built over the URL's bytes,
//! with no network request.

use super::*;

const DATA_DEFAULT_TYPE: &str = "text/plain;charset=US-ASCII";
const OK_TEXT: &str = "OK";
const OK_STATUS: f64 = 200.0;

/// Resolves the fetch with a basic `200 OK` response over `bytes`.
fn respond_with_bytes(
    c: &mut Context<'_>,
    state: RootId,
    bytes: Vec<u8>,
    headers_list: &[(&str, String)],
) -> Result<(), RootedError> {
    let url = current_url(c, state)?;
    let body = body::from_bytes(c, bytes)?;
    let (object, response) =
        response::create(c, BASIC, OK_STATUS, OK_TEXT, Guard::Immutable, body, &[url])?;
    let headers_state = get(c, response, response::field::HEADERS_STATE)?;
    for (name, value) in headers_list {
        headers::append_raw(c, headers_state, name, value)?;
    }
    finish(c, state)?;
    let promise = get(c, state, PROMISE)?;
    c.resolve_promise_rooted(promise, object)
}

/// A `data:` URL's body and MIME type (the Fetch standard's data URL processor).
fn parse_data_url(url: &str) -> Option<(Vec<u8>, String)> {
    let rest = url.get("data:".len()..)?;
    let rest = rest.split('#').next().unwrap_or_default();
    let (meta, data) = rest.split_once(',')?;
    let meta = meta.trim_matches(|character: char| character.is_ascii_whitespace());
    let (meta, base64) = match meta.rsplit_once(';') {
        Some((head, tail)) if tail.trim().eq_ignore_ascii_case("base64") => (head, true),
        _ => (meta, false),
    };
    let decoded: Vec<u8> = percent_decode(data);
    let bytes = if base64 {
        let text: String = decoded
            .iter()
            .map(|&byte| byte as char)
            .filter(|character| !character.is_ascii_whitespace())
            .collect();
        crate::modules::buffer_binding_shared_vm::forgiving_base64(
            &text.encode_utf16().collect::<Vec<_>>(),
        )
        .ok()?
    } else {
        decoded
    };
    let mime = if meta.starts_with(';') {
        format!("text/plain{meta}")
    } else {
        meta.to_owned()
    };
    let mime = if mime.is_empty() || !mime.contains('/') {
        DATA_DEFAULT_TYPE.to_owned()
    } else {
        mime
    };
    Some((bytes, mime))
}

pub(super) fn data_fetch(c: &mut Context<'_>, state: RootId, url: &str) -> Result<(), RootedError> {
    match parse_data_url(url) {
        Some((bytes, mime)) => respond_with_bytes(c, state, bytes, &[("content-type", mime)]),
        None => {
            let error = network_error_because(c, "invalid data: URL")?;
            fail(c, state, error)
        }
    }
}

pub(super) fn blob_fetch(c: &mut Context<'_>, state: RootId, url: &str) -> Result<(), RootedError> {
    let url_value = c.string_rooted(url);
    let blob = crate::modules::blob_shared_vm::resolve_object_url(c, url_value)?;
    let method = get(c, state, METHOD)?;
    let method = c.to_string(method)?;
    if is_undefined(c, blob) || method != "GET" {
        let error = network_error_because(c, "invalid method")?;
        return fail(c, state, error);
    }
    let bytes = crate::modules::blob_shared_vm::chunks(c, blob)?.concat();
    let kind = crate::modules::blob_shared_vm::type_of(c, blob)?;
    let length = bytes.len().to_string();
    respond_with_bytes(
        c,
        state,
        bytes,
        &[("content-length", length), ("content-type", kind)],
    )
}
