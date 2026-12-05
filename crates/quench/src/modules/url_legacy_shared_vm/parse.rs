//! `Url.prototype.parse` (lib/url.js): one pass over the input, then the simple-path shortcut,
//! the protocol, the slashes, the authority and the tail (fragment, query, pathname, href).
use super::authority::parse_authority;
use super::scan::{auto_escape, has_auth_host, protocol_prefix, simple_path};
use super::*;

/// The first code point above the C0 controls and space, which `parse` trims.
const FIRST_NON_CONTROL: u32 = 33;

/// What `Url.prototype.parse` was asked for.
pub(super) struct ParseRequest {
    pub(super) parse_query: bool,
    pub(super) slashes_denote_host: bool,
}

/// What `parse` learns from the input in one pass.
#[derive(Default)]
struct Scan {
    /// The trimmed text, with backslashes read as slashes.
    rest: String,
    has_hash: bool,
    has_at: bool,
    split: bool,
}

/// The span `parse` keeps of the input: from its first non-whitespace character to the start
/// of the whitespace that trails it. `last` is where the text not yet copied begins.
#[derive(Default)]
struct Span {
    start: Option<usize>,
    end: Option<usize>,
    in_whitespace: bool,
    last: usize,
}

impl Span {
    /// Advances over the character at `index`; false while it is leading whitespace.
    fn advance(&mut self, index: usize, whitespace: bool) -> bool {
        if self.start.is_none() {
            if whitespace {
                return false;
            }
            self.start = Some(index);
            self.last = index;
        } else if self.in_whitespace {
            if !whitespace {
                self.end = None;
                self.in_whitespace = false;
            }
        } else if whitespace {
            self.end = Some(index);
            self.in_whitespace = true;
        }
        true
    }

    /// Copies the span's text into `rest`, after what backslashes already copied there.
    fn trim_into(&self, input: &str, rest: &mut String) {
        let Some(start) = self.start else {
            return;
        };
        if self.last == start {
            *rest = match self.end {
                None => input[start..].to_owned(),
                Some(end) => input[start..end].to_owned(),
            };
        } else {
            match self.end {
                None if self.last < input.len() => rest.push_str(&input[self.last..]),
                Some(end) if self.last < end => rest.push_str(&input[self.last..end]),
                _ => {}
            }
        }
    }
}

impl Scan {
    /// Classifies the character at `index`, which the span has taken.
    fn note(&mut self, span: &mut Span, input: &str, index: usize, character: char) {
        if self.split {
            if character == '#' {
                self.has_hash = true;
            }
            return;
        }
        match character {
            '@' => self.has_at = true,
            '#' => {
                self.has_hash = true;
                self.split = true;
            }
            '?' => self.split = true,
            '\\' => {
                self.rest.push_str(&input[span.last..index]);
                self.rest.push('/');
                span.last = index + 1;
            }
            _ => {}
        }
    }
}

/// `parse`'s pass over the input.
fn scan_input(input: &str) -> Scan {
    let mut scan = Scan::default();
    let mut span = Span::default();
    for (index, character) in input.char_indices() {
        let whitespace = (character as u32) < FIRST_NON_CONTROL
            || character == NO_BREAK_SPACE
            || character == ZERO_WIDTH_NO_BREAK_SPACE;
        if span.advance(index, whitespace) {
            scan.note(&mut span, input, index, character);
        }
    }
    span.trim_into(input, &mut scan.rest);
    scan
}

/// `Url.prototype.parse(url, parseQueryString, slashesDenoteHost)` into `url`.
pub(super) fn parse(
    c: &mut Context<'_>,
    url: &mut Legacy,
    input: &str,
    request: &ParseRequest,
) -> Result<(), RootedError> {
    let mut scan = scan_input(input);
    if try_simple_path(c, url, &scan, request)? {
        return Ok(());
    }
    let lower_protocol = take_protocol(url, &mut scan.rest);
    let lower = lower_protocol.as_deref();
    let hostless = is_hostless(lower);
    let slashes = take_slashes(url, &mut scan.rest, request, lower, hostless);
    let mut rest = scan.rest;
    if has_authority(lower, hostless, slashes) {
        rest = parse_authority(c, url, rest, input)?;
    }
    if !lower.is_some_and(|protocol| UNSAFE.contains(&protocol)) {
        rest = auto_escape(&rest);
    }
    store_tail(c, url, rest, request, lower)
}

/// The `simplePathPattern` shortcut: a rooted path without a host, `#` or `@` is stored as it is.
fn try_simple_path(
    c: &mut Context<'_>,
    url: &mut Legacy,
    scan: &Scan,
    request: &ParseRequest,
) -> Result<bool, RootedError> {
    if request.slashes_denote_host || scan.has_hash || scan.has_at {
        return Ok(false);
    }
    let Some((pathname, search)) = simple_path(&scan.rest) else {
        return Ok(false);
    };
    url.path = Some(scan.rest.clone());
    url.href = Some(scan.rest.clone());
    url.pathname = Some(pathname.to_owned());
    store_search(c, url, search, request.parse_query)?;
    Ok(true)
}

/// The protocol `rest` starts with: stored lowercased in `url`, and removed from `rest`.
fn take_protocol(url: &mut Legacy, rest: &mut String) -> Option<String> {
    let protocol = protocol_prefix(rest.as_str()).map(str::to_owned)?;
    let lower = protocol.to_lowercase();
    url.protocol = Some(lower.clone());
    rest.drain(..protocol.len());
    Some(lower)
}

/// The `//` after the protocol, read off `rest` and marked in `url.slashes`; whether it was
/// there.
fn take_slashes(
    url: &mut Legacy,
    rest: &mut String,
    request: &ParseRequest,
    lower: Option<&str>,
    hostless: bool,
) -> bool {
    if !(request.slashes_denote_host || lower.is_some() || has_auth_host(rest.as_str())) {
        return false;
    }
    let slashes = rest.starts_with("//");
    if slashes && !hostless {
        rest.drain(.."//".len());
        url.slashes = Some(true);
    }
    slashes
}

/// Whether an authority follows: `//`, or a protocol that is not hostless and not slashed.
fn has_authority(lower: Option<&str>, hostless: bool, slashes: bool) -> bool {
    !hostless && (slashes || (lower.is_some() && !slashed(lower)))
}

/// The query `parse` stores: the text, or `querystring.parse` of it.
fn query(
    c: &mut Context<'_>,
    text: &str,
    parse_query: bool,
) -> Result<(Query, String), RootedError> {
    if !parse_query {
        return Ok((Query::Text, text.to_owned()));
    }
    let querystring = crate::host::shared_vm::commonjs::builtin!(c, "querystring")?;
    let parse = get(c, querystring, "parse")?;
    let text = c.string_rooted(text);
    let object = c.call_rooted(parse, querystring, &[text])?;
    Ok((Query::Object(object), String::new()))
}

/// The `search` and `query` of a parse: `search` starts with its `?`, when present.
fn store_search(
    c: &mut Context<'_>,
    url: &mut Legacy,
    search: Option<&str>,
    parse_query: bool,
) -> Result<(), RootedError> {
    match search {
        Some(search) => {
            url.search = Some(search.to_owned());
            url.query = Some(query(c, &search[1..], parse_query)?);
        }
        None if parse_query => {
            url.search = None;
            url.query = Some(query(c, "", true)?);
        }
        None => {}
    }
    Ok(())
}

/// The pathname: the text before the query or the fragment, when that is not empty.
fn store_pathname(url: &mut Legacy, rest: String, first: Option<usize>) {
    match first {
        None if !rest.is_empty() => url.pathname = Some(rest),
        Some(first) if first > 0 => url.pathname = Some(rest[..first].to_owned()),
        _ => {}
    }
}

/// The fragment, query, pathname, path and href that end a parse.
fn store_tail(
    c: &mut Context<'_>,
    url: &mut Legacy,
    rest: String,
    request: &ParseRequest,
    lower: Option<&str>,
) -> Result<(), RootedError> {
    let hash_index = rest.find('#');
    if let Some(index) = hash_index {
        url.hash = Some(rest[index..].to_owned());
    }
    let before_hash = &rest[..hash_index.unwrap_or(rest.len())];
    let question_index = before_hash.find('?');
    let search = question_index.map(|question| &before_hash[question..]);
    store_search(c, url, search, request.parse_query)?;
    store_pathname(url, rest, question_index.or(hash_index));
    if slashed(lower) && has_text(&url.hostname) && !has_text(&url.pathname) {
        url.pathname = Some("/".to_owned());
    }
    if has_text(&url.pathname) || has_text(&url.search) {
        url.join_path();
    }
    url.set_href(c)
}
