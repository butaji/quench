//! `url.urlToHttpOptions` (lib/url.js): a WHATWG URL as the options object `http.request` takes.
use super::*;
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};

/// The `URL` fields `urlToHttpOptions` reads, in the order it reads them.
const HTTP_FIELDS: [&str; 9] = [
    "protocol", "hostname", "hash", "search", "pathname", "href", "port", "username", "password",
];

/// `url.urlToHttpOptions(url)`.
pub(crate) fn url_to_http_options(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let url = arg(c, args, 0);
    if !c.is_object_rooted(url)? {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            c, url, "url", "Object",
        )?);
    }
    let options = c.null_object_rooted()?;
    copy_own_properties(c, url, options)?;
    let [protocol, hostname, hash, search, pathname, href, port, username, password] =
        read_http_fields(c, url)?;
    define_location(
        c,
        options,
        [protocol, hostname, hash, search, pathname, href],
    )?;
    define_port(c, options, port)?;
    define_auth(c, options, username, password)?;
    Ok(options)
}

/// Copies the enumerable own properties of the URL object onto `options`.
fn copy_own_properties(
    c: &mut Context<'_>,
    url: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    for key in c.enumerable_own_keys_rooted(url, true, true)? {
        let value = c.get_property_rooted(url, key)?;
        install_members(
            c,
            options,
            &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
            Attrs::ENUMERABLE,
            &[value],
        )?;
    }
    Ok(())
}

fn read_http_fields(c: &mut Context<'_>, url: RootId) -> Result<[RootId; 9], RootedError> {
    let mut fields = Vec::new();
    for name in HTTP_FIELDS {
        fields.push(get(c, url, name)?);
    }
    <[RootId; 9]>::try_from(fields).map_err(|_| RootedError::host("URL fields read"))
}

/// The protocol, hostname, hash, search, pathname, `path` and href of the options.
fn define_location(
    c: &mut Context<'_>,
    options: RootId,
    [protocol, hostname, hash, search, pathname, href]: [RootId; 6],
) -> Result<(), RootedError> {
    install_members(
        c,
        options,
        &[Member::Data(Key::Name("protocol"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[protocol],
    )?;
    let hostname = unbracketed_hostname(c, hostname)?;
    install_members(
        c,
        options,
        &[Member::Data(Key::Name("hostname"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[hostname],
    )?;
    install_members(
        c,
        options,
        &[Member::Data(Key::Name("hash"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[hash],
    )?;
    install_members(
        c,
        options,
        &[Member::Data(Key::Name("search"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[search],
    )?;
    install_members(
        c,
        options,
        &[Member::Data(Key::Name("pathname"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[pathname],
    )?;
    let path = path_text(c, pathname, search)?;
    install_members(
        c,
        options,
        &[Member::Data(Key::Name("path"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[path],
    )?;
    install_members(
        c,
        options,
        &[Member::Data(Key::Name("href"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[href],
    )
}

/// The hostname without the brackets of an IPv6 literal.
fn unbracketed_hostname(c: &mut Context<'_>, hostname: RootId) -> Result<RootId, RootedError> {
    match c.string_text(hostname)? {
        Some(text) if text.starts_with('[') => {
            let end = text.len().saturating_sub(1).max(1);
            Ok(c.string_rooted(&text[1..end]))
        }
        _ => Ok(hostname),
    }
}

/// The pathname followed by the search, each as text (empty when falsy).
fn path_text(c: &mut Context<'_>, pathname: RootId, search: RootId) -> Result<RootId, RootedError> {
    let pathname = truthy_text(c, pathname)?;
    let search = truthy_text(c, search)?;
    let path = format!("{pathname}{search}");
    Ok(c.string_rooted(&path))
}

/// The text of a truthy value, or the empty string.
fn truthy_text(c: &mut Context<'_>, value: RootId) -> Result<String, RootedError> {
    if c.truthy_rooted(value)? {
        c.to_string(value)
    } else {
        Ok(String::new())
    }
}

/// The `port` as a number, unless it is the empty string.
fn define_port(c: &mut Context<'_>, options: RootId, port: RootId) -> Result<(), RootedError> {
    if c.string_text(port)?.as_deref() != Some("") {
        let number = c.to_number(port)?;
        let number = c.number(number);
        install_members(
            c,
            options,
            &[Member::Data(Key::Name("port"), DataValue::Capture(0))],
            Attrs::ENUMERABLE,
            &[number],
        )?;
    }
    Ok(())
}

/// The `auth` of `username:password`, decoded, when either is set.
fn define_auth(
    c: &mut Context<'_>,
    options: RootId,
    username: RootId,
    password: RootId,
) -> Result<(), RootedError> {
    if !(c.truthy_rooted(username)? || c.truthy_rooted(password)?) {
        return Ok(());
    }
    let username = c.to_string(username)?;
    let password = c.to_string(password)?;
    let auth = format!(
        "{}:{}",
        decode_uri_component(c, &username)?,
        decode_uri_component(c, &password)?
    );
    let auth = c.string_rooted(&auth);
    install_members(
        c,
        options,
        &[Member::Data(Key::Name("auth"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[auth],
    )
}
