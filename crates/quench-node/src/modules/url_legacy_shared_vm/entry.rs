//! The `Url` methods and the `url` module functions over `Legacy`: each reads its receiver or
//! arguments, runs one algorithm and writes the result back.
use super::constructor::{is_url_instance, new_url};
use super::parse::{ParseRequest, parse};
use super::resolve::resolve_object;
use super::*;
use crate::modules::js::arg;

/// `parse` with slashes denoting a host, for the relative and source URLs of `resolve`.
const HOST_REQUEST: ParseRequest = ParseRequest {
    parse_query: false,
    slashes_denote_host: true,
};
/// The index of `url.parse`'s `slashesDenoteHost` argument.
const SLASHES_DENOTE_HOST_ARG: usize = 2;
/// `parse` as `url.format` of a string reads it.
const PLAIN_REQUEST: ParseRequest = ParseRequest {
    parse_query: false,
    slashes_denote_host: false,
};

/// `text` parsed into a fresh `Url`.
fn parsed(c: &mut Context<'_>, text: &str, request: &ParseRequest) -> Result<Legacy, RootedError> {
    let mut url = Legacy::default();
    parse(c, &mut url, text, request)?;
    Ok(url)
}

/// The serialization of `url` as a string value.
fn format_to_string(c: &mut Context<'_>, url: &Legacy) -> Result<RootId, RootedError> {
    let text = url.format(c)?;
    Ok(c.string_rooted(&text))
}

/// `url.parse(input, parseQueryString, slashesDenoteHost)` into `this`.
fn parse_into(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Result<(), RootedError> {
    let input = arg(c, args, 0);
    let Some(text) = c.string_text(input)? else {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            c, input, "url", "string",
        )?);
    };
    let parse_query = arg(c, args, 1);
    let slashes_denote_host = arg(c, args, SLASHES_DENOTE_HOST_ARG);
    let request = ParseRequest {
        parse_query: c.truthy_rooted(parse_query)?,
        slashes_denote_host: c.truthy_rooted(slashes_denote_host)?,
    };
    let mut url = Legacy::read(c, this)?;
    parse(c, &mut url, &text, &request)?;
    url.write(c, this)
}

pub(crate) fn parse_method(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    parse_into(c, this, args)?;
    Ok(this)
}

/// `urlParse(url, parseQueryString, slashesDenoteHost)`.
pub(crate) fn parse_function(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let input = arg(c, args, 0);
    if is_url_instance(c, input)? {
        return Ok(input);
    }
    let url = new_url(c)?;
    parse_into(c, url, args)?;
    Ok(url)
}

pub(crate) fn format_method(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let url = Legacy::read(c, this)?;
    format_to_string(c, &url)
}

pub(crate) fn parse_host_method(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let mut url = Legacy::read(c, this)?;
    url.parse_host();
    url.write(c, this)?;
    Ok(c.undefined())
}

/// A relative URL argument: a string parsed with slashes denoting a host, or an object.
fn relative_of(c: &mut Context<'_>, relative: RootId) -> Result<Legacy, RootedError> {
    match c.string_text(relative)? {
        Some(text) => parsed(c, &text, &HOST_REQUEST),
        None => Legacy::read(c, relative),
    }
}

/// `urlParse(source, false, true)` for `resolve` and `resolveObject`.
fn source_of(c: &mut Context<'_>, source: RootId) -> Result<Legacy, RootedError> {
    if is_url_instance(c, source)? {
        return Legacy::read(c, source);
    }
    let Some(text) = c.string_text(source)? else {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            c, source, "url", "string",
        )?);
    };
    parsed(c, &text, &HOST_REQUEST)
}

/// The object of `resolveObject` for `source` and a relative URL argument.
fn resolved_object(
    c: &mut Context<'_>,
    source: &Legacy,
    relative: RootId,
) -> Result<RootId, RootedError> {
    let relative = relative_of(c, relative)?;
    let result = resolve_object(c, source, &relative)?;
    let object = new_url(c)?;
    result.write(c, object)?;
    Ok(object)
}

pub(crate) fn resolve_object_method(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let source = Legacy::read(c, this)?;
    let relative = arg(c, args, 0);
    resolved_object(c, &source, relative)
}

pub(crate) fn resolve_method(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let source = Legacy::read(c, this)?;
    let relative = arg(c, args, 0);
    let relative = relative_of(c, relative)?;
    let result = resolve_object(c, &source, &relative)?;
    format_to_string(c, &result)
}

/// `url.resolve(source, relative)`.
pub(crate) fn resolve_function(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let source = arg(c, args, 0);
    let source = source_of(c, source)?;
    let relative = arg(c, args, 1);
    let relative = relative_of(c, relative)?;
    let result = resolve_object(c, &source, &relative)?;
    format_to_string(c, &result)
}

/// `url.resolveObject(source, relative)`.
pub(crate) fn resolve_object_function(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let source = arg(c, args, 0);
    let relative = arg(c, args, 1);
    if !c.truthy_rooted(source)? {
        return Ok(relative);
    }
    let source = source_of(c, source)?;
    resolved_object(c, &source, relative)
}

/// `url.format(urlObject, options)`.
pub(crate) fn format_function(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let object = arg(c, args, 0);
    match c.string_text(object)? {
        Some(text) => {
            let url = parsed(c, &text, &PLAIN_REQUEST)?;
            format_to_string(c, &url)
        }
        None => format_object(c, object, args),
    }
}

/// `url.format` of a value that is not a string: a URL-like object formats as its WHATWG URL,
/// any other object as its legacy fields.
fn format_object(
    c: &mut Context<'_>,
    object: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    if type_of(c, object) != ValueType::Object {
        return Err(
            crate::modules::util_shared_vm::argument_type_error_with_expected(
                c,
                object,
                "urlObject",
                "one of type object or string",
            )?,
        );
    }
    if crate::modules::url_shared_vm::is_url_like(c, object)? {
        let options = arg(c, args, 1);
        let href = get(c, object, "href")?;
        return crate::modules::url_shared_vm::format_whatwg(c, href, options);
    }
    let url = Legacy::read(c, object)?;
    format_to_string(c, &url)
}
