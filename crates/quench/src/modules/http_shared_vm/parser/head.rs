//! Head parsing: the request or status line, the header lines and their positions.

use super::*;
use crate::modules::buffer_codec::latin1_text;
use crate::modules::http_protocol::is_http_token_char;

/// The DEL control byte: no request target or strict header value holds it.
const DEL: u8 = 0x7f;
/// A request or status line's space-separated parts: method, target and version, or version,
/// status and reason.
const LINE_PARTS: usize = 3;

/// The head and where each of its header values starts.
pub(super) fn parse_head(
    kind: Kind,
    bytes: &[u8],
    lenient: bool,
) -> Result<(Head, Vec<usize>), (Failure, usize)> {
    let line_end = find(bytes, CRLF).unwrap_or(bytes.len());
    let line = &bytes[..line_end];
    let mut head = Head::default();
    let mut parts = line.splitn(LINE_PARTS, |&byte| byte == b' ');
    let first = parts.next().unwrap_or_default();
    let second = parts.next().ok_or((failure::INVALID_CONSTANT, line_end))?;
    let third = parts.next();
    match kind {
        Kind::Request => request_line(&mut head, first, second, third, line_end)?,
        Kind::Response => status_line(&mut head, first, second, third)?,
    }
    let start = line_end + CRLF.len();
    let rest = bytes.get(start..).unwrap_or_default();
    let (headers, offsets) = header_lines(rest, start, lenient)?.into_iter().unzip();
    head.headers = headers;
    Ok((head, offsets))
}

/// A request line: `method SP target SP version`.
fn request_line(
    head: &mut Head,
    first: &[u8],
    second: &[u8],
    third: Option<&[u8]>,
    line_end: usize,
) -> Result<(), (Failure, usize)> {
    head.method = latin1_text(first);
    if second.is_empty() || second.iter().any(|&byte| byte <= b' ' || byte == DEL) {
        return Err((failure::INVALID_URL, first.len() + 1));
    }
    head.url = latin1_text(second);
    let version = third.ok_or((failure::INVALID_CONSTANT, line_end))?;
    (head.major, head.minor) = version_of(version)?;
    Ok(())
}

/// A status line: `version SP status SP reason`.
fn status_line(
    head: &mut Head,
    first: &[u8],
    second: &[u8],
    third: Option<&[u8]>,
) -> Result<(), (Failure, usize)> {
    (head.major, head.minor) = version_of(first)?;
    if second.len() != STATUS_DIGITS || !second.iter().all(u8::is_ascii_digit) {
        return Err((failure::INVALID_STATUS, first.len() + 1));
    }
    head.status = latin1_text(second)
        .parse()
        .map_err(|_| (failure::INVALID_STATUS, first.len() + 1))?;
    head.reason = latin1_text(third.unwrap_or_default());
    Ok(())
}

/// `HTTP/<digit>.<digit>`.
fn version_of(bytes: &[u8]) -> Result<(u8, u8), (Failure, usize)> {
    let Some(digits) = bytes.strip_prefix(HTTP_PREFIX.as_bytes()) else {
        return Err((failure::INVALID_CONSTANT, 0));
    };
    match digits {
        [major, b'.', minor] if major.is_ascii_digit() && minor.is_ascii_digit() => {
            Ok((major - b'0', minor - b'0'))
        }
        _ => Err((failure::INVALID_VERSION, 0)),
    }
}

/// Header lines `name: value`, each value without its surrounding whitespace, with the
/// position its value starts at; `base` is where `bytes` starts in the input. A `lenient`
/// parser (llhttp's lenient headers) accepts any byte in a value.
pub(super) fn header_lines(
    bytes: &[u8],
    base: usize,
    lenient: bool,
) -> Result<Vec<((String, String), usize)>, (Failure, usize)> {
    let mut headers = Vec::new();
    if bytes.is_empty() {
        return Ok(headers);
    }
    for (start, line) in split_lines(bytes) {
        let at = base + start;
        if let Some(position) = line.iter().position(|&byte| byte == b'\r' || byte == b'\n') {
            return Err((failure::LF_EXPECTED, at + position));
        }
        let colon = line.iter().position(|&byte| byte == b':');
        let name = &line[..colon.unwrap_or(line.len())];
        let invalid = name
            .iter()
            .position(|&byte| !is_http_token_char(char::from(byte)));
        let Some(colon) = colon.filter(|_| invalid.is_none() && !name.is_empty()) else {
            return Err((
                failure::INVALID_HEADER_TOKEN,
                at + invalid.unwrap_or(name.len()),
            ));
        };
        let value_at = at + colon + 1;
        let value = trim_whitespace(&line[colon + 1..]);
        if let Some(position) = value
            .iter()
            .position(|&byte| !lenient && byte != b'\t' && (byte < b' ' || byte == DEL))
        {
            return Err((failure::INVALID_HEADER_VALUE, value_at + position));
        }
        headers.push(((latin1_text(name), latin1_text(value)), value_at));
    }
    Ok(headers)
}

/// The lines of `bytes`, each with where it starts.
fn split_lines(bytes: &[u8]) -> impl Iterator<Item = (usize, &[u8])> {
    let mut rest = Some((0, bytes));
    std::iter::from_fn(move || {
        let (start, current) = rest?;
        match find(current, CRLF) {
            Some(end) => {
                rest = Some((start + end + CRLF.len(), &current[end + CRLF.len()..]));
                Some((start, &current[..end]))
            }
            None => {
                rest = None;
                Some((start, current))
            }
        }
    })
}

/// Where each line of `bytes` ends.
pub(super) fn line_ends(bytes: &[u8]) -> impl Iterator<Item = usize> + '_ {
    split_lines(bytes).map(|(start, line)| start + line.len())
}

fn trim_whitespace(bytes: &[u8]) -> &[u8] {
    let is_space = |byte: &u8| *byte == b' ' || *byte == b'\t';
    let start = bytes
        .iter()
        .position(|byte| !is_space(byte))
        .unwrap_or(bytes.len());
    let end = bytes
        .iter()
        .rposition(|byte| !is_space(byte))
        .map_or(start, |end| end + 1);
    &bytes[start..end]
}
