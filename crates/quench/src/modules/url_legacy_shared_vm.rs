//! Node's legacy URL API (lib/url.js): the `Url` class with `parse`, `format`, `resolve`,
//! `resolveObject` and `parseHost`, and the module functions over it. This file holds the
//! `Url` fields and their object form; the algorithms live in the child modules.
#[path = "url_legacy_shared_vm/authority.rs"]
mod authority;
#[path = "url_legacy_shared_vm/constructor.rs"]
mod constructor;
#[path = "url_legacy_shared_vm/entry.rs"]
mod entry;
#[path = "url_legacy_shared_vm/format.rs"]
mod format;
#[path = "url_legacy_shared_vm/parse.rs"]
mod parse;
#[path = "url_legacy_shared_vm/resolve.rs"]
mod resolve;
#[path = "url_legacy_shared_vm/resolve_path.rs"]
mod resolve_path;
#[path = "url_legacy_shared_vm/scan.rs"]
mod scan;

use crate::modules::js::{Context, get};
use crate::modules::util_shared_vm::type_of_value as type_of;
pub(crate) use constructor::{class, construct};
pub(crate) use entry::{
    format_function, format_method, parse_function, parse_host_method, parse_method,
    resolve_function, resolve_method, resolve_object_function, resolve_object_method,
};
use quench_runtime::{RootId, RootedError, ValueType};

/// The `Url` fields, in the order its constructor creates them.
const FIELDS: [&str; 12] = [
    "protocol", "slashes", "auth", "host", "port", "hostname", "hash", "search", "query",
    "pathname", "path", "href",
];
/// `hostnameMaxLen`.
const HOSTNAME_MAX_LENGTH: usize = 255;
/// Protocols whose URLs never have a hostname.
const HOSTLESS: &[&str] = &["javascript", "javascript:"];
/// Protocols that may hold characters `autoEscapeStr` would escape.
const UNSAFE: &[&str] = &["javascript", "javascript:"];
/// Protocols that always contain a `//` bit.
const SLASHED: &[&str] = &[
    "http", "http:", "https", "https:", "ftp", "ftp:", "gopher", "gopher:", "file", "file:", "ws",
    "ws:", "wss", "wss:",
];
/// `forbiddenHostChars` and, for IPv6, `forbiddenHostCharsIpv6`.
const FORBIDDEN_HOST: &[char] = &[
    '\0', '\t', '\n', '\r', ' ', '#', '%', '/', ':', '<', '>', '?', '@', '[', '\\', ']', '^', '|',
];
const FORBIDDEN_HOST_IPV6: &[char] = &[
    '\0', '\t', '\n', '\r', ' ', '#', '%', '/', '<', '>', '?', '@', '\\', '^', '|',
];
/// Characters that end a hostname in the host scan, and characters never allowed in one.
const HOST_ENDING: &[char] = &['#', '/', '?'];
const NON_HOST: &[char] = &[
    '\t', '\n', '\r', ' ', '"', '%', '\'', ';', '<', '>', '\\', '^', '`', '{', '|', '}',
];
/// `escapedCodes`: what `autoEscapeStr` writes for each character it escapes.
const AUTO_ESCAPES: &[(char, &str)] = &[
    ('\t', "%09"),
    ('\n', "%0A"),
    ('\r', "%0D"),
    (' ', "%20"),
    ('"', "%22"),
    ('\'', "%27"),
    ('<', "%3C"),
    ('>', "%3E"),
    ('\\', "%5C"),
    ('^', "%5E"),
    ('`', "%60"),
    ('{', "%7B"),
    ('|', "%7C"),
    ('}', "%7D"),
];
/// The whitespace `parse` trims beyond the C0 controls and space.
const NO_BREAK_SPACE: char = '\u{a0}';
const ZERO_WIDTH_NO_BREAK_SPACE: char = '\u{feff}';
const INVALID_PORT_DEPRECATION: &str = "DEP0170";

/// A `Url` object's query: its text, or a parsed object.
#[derive(Clone, Copy)]
enum Query {
    Text,
    Object(RootId),
}

/// A `Url` object's fields as `parse`, `format` and `resolveObject` read them: a missing
/// field is null.
#[derive(Clone, Default)]
struct Legacy {
    protocol: Option<String>,
    slashes: Option<bool>,
    auth: Option<String>,
    host: Option<String>,
    port: Option<String>,
    hostname: Option<String>,
    hash: Option<String>,
    search: Option<String>,
    query: Option<(Query, String)>,
    pathname: Option<String>,
    path: Option<String>,
    href: Option<String>,
}

fn has_text(field: &Option<String>) -> bool {
    field.as_deref().is_some_and(|text| !text.is_empty())
}

fn slashed(protocol: Option<&str>) -> bool {
    protocol.is_some_and(|protocol| SLASHED.contains(&protocol))
}

fn is_hostless(protocol: Option<&str>) -> bool {
    protocol.is_some_and(|protocol| HOSTLESS.contains(&protocol))
}

fn text_value(c: &mut Context<'_>, field: &Option<String>) -> RootId {
    match field {
        Some(text) => c.string_rooted(text),
        None => c.null(),
    }
}

fn text_field(
    c: &mut Context<'_>,
    object: RootId,
    name: &str,
) -> Result<Option<String>, RootedError> {
    let value = get(c, object, name)?;
    match type_of(c, value) {
        ValueType::Undefined | ValueType::Null => Ok(None),
        ValueType::Boolean
        | ValueType::Number
        | ValueType::String
        | ValueType::Symbol
        | ValueType::BigInt
        | ValueType::Object
        | ValueType::Function => c.to_string(value).map(Some),
    }
}

impl Legacy {
    fn read(c: &mut Context<'_>, object: RootId) -> Result<Self, RootedError> {
        let slashes = get(c, object, "slashes")?;
        let slashes = match type_of(c, slashes) {
            ValueType::Undefined | ValueType::Null => None,
            ValueType::Boolean
            | ValueType::Number
            | ValueType::String
            | ValueType::Symbol
            | ValueType::BigInt
            | ValueType::Object
            | ValueType::Function => Some(c.truthy_rooted(slashes)?),
        };
        let query = get(c, object, "query")?;
        let query = match type_of(c, query) {
            ValueType::Undefined | ValueType::Null => None,
            ValueType::Object => Some((Query::Object(query), String::new())),
            ValueType::Boolean
            | ValueType::Number
            | ValueType::String
            | ValueType::Symbol
            | ValueType::BigInt
            | ValueType::Function => Some((Query::Text, c.to_string(query)?)),
        };
        Ok(Self {
            protocol: text_field(c, object, "protocol")?,
            slashes,
            auth: text_field(c, object, "auth")?,
            host: text_field(c, object, "host")?,
            port: text_field(c, object, "port")?,
            hostname: text_field(c, object, "hostname")?,
            hash: text_field(c, object, "hash")?,
            search: text_field(c, object, "search")?,
            query,
            pathname: text_field(c, object, "pathname")?,
            path: text_field(c, object, "path")?,
            href: text_field(c, object, "href")?,
        })
    }

    fn write(&self, c: &mut Context<'_>, object: RootId) -> Result<(), RootedError> {
        for name in FIELDS {
            let value = self.field_value(c, name);
            let key = c.string_rooted(name);
            c.set_property_rooted(object, key, value, object)?;
        }
        Ok(())
    }

    fn field_value(&self, c: &mut Context<'_>, name: &str) -> RootId {
        match name {
            "slashes" => match self.slashes {
                Some(slashes) => c.boolean(slashes),
                None => c.null(),
            },
            "query" => match &self.query {
                None => c.null(),
                Some((Query::Object(object), _)) => *object,
                Some((_, text)) => c.string_rooted(text),
            },
            _ => text_value(c, self.text_slot(name)),
        }
    }

    fn text_slot(&self, name: &str) -> &Option<String> {
        match name {
            "protocol" => &self.protocol,
            "auth" => &self.auth,
            "host" => &self.host,
            "port" => &self.port,
            "hostname" => &self.hostname,
            "hash" => &self.hash,
            "search" => &self.search,
            "pathname" => &self.pathname,
            "path" => &self.path,
            _ => &self.href,
        }
    }

    /// `Url.prototype.parseHost`.
    fn parse_host(&mut self) {
        let mut host = self.host.clone().unwrap_or_default();
        if let Some(colon) = host.rfind(':') {
            let port = &host[colon + 1..];
            if port.bytes().all(|byte| byte.is_ascii_digit()) {
                if !port.is_empty() {
                    self.port = Some(port.to_owned());
                }
                host.truncate(colon);
            }
        }
        if !host.is_empty() {
            self.hostname = Some(host);
        }
    }

    /// `path`: the pathname followed by the search.
    fn join_path(&mut self) {
        self.path = Some(format!(
            "{}{}",
            self.pathname.as_deref().unwrap_or_default(),
            self.search.as_deref().unwrap_or_default()
        ));
    }
}
