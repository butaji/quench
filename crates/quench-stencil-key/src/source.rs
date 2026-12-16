/// The build script formats each symbol and its invocation into the same
/// buffer. Keep the repeated string appends in the optimized projection.
pub struct RowSource<'a>(pub &'a mut String);

impl std::fmt::Write for RowSource<'_> {
    fn write_str(&mut self, text: &str) -> std::fmt::Result {
        self.0.push_str(text);
        Ok(())
    }
}

/// Width of a `\x` escape: the backslash and the byte it escapes.
const ESCAPE_WIDTH: usize = 2;
/// Width of a comment's opening or closing delimiter (`//`, `/*`, `*/`).
const DELIMITER_WIDTH: usize = 2;
/// Width of a character literal's two quotes.
const CHAR_QUOTES_WIDTH: usize = 2;
/// Width of a raw string's opening `r` and quote, before its hashes.
const RAW_OPEN_WIDTH: usize = 2;
/// How far before a literal the byte that could end an identifier lies, past a `b` prefix.
const BYTE_PREFIX_LOOKBEHIND: usize = 2;
/// The first byte of a multi-byte UTF-8 sequence is at or above this value.
const UTF8_LEAD_LIMIT: u8 = 0x80;
/// Leading bytes from which a UTF-8 sequence is four bytes long.
const UTF8_FOUR_BYTE_LEAD: u8 = 0xf0;
/// Leading bytes from which a UTF-8 sequence is three bytes long.
const UTF8_THREE_BYTE_LEAD: u8 = 0xe0;
/// Byte widths of the UTF-8 sequences led by a byte at or above `UTF8_LEAD_LIMIT`.
const UTF8_TWO_BYTES: usize = 2;
const UTF8_THREE_BYTES: usize = 3;
const UTF8_FOUR_BYTES: usize = 4;

/// A Rust source's tokens as text: its comments and runs of whitespace each one space, its literals as written. A
/// shard's IR depends on its sources only through their tokens (the stencil flags drop panic locations, the one place
/// a line number reaches IR), so an edit that only moves lines or rewrites comments leaves every shard key, and so
/// the digest, as it was, and no shard's IR is emitted again.
pub fn tokens(source: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(source.len());
    let mut run = source;
    let mut rest = source;
    while let [byte, tail @ ..] = rest {
        let here = rest;
        rest = tail;
        match byte {
            // Keep canonical spaces in the run unless a comment could follow.
            b' ' if here.len() < run.len()
                && matches!(tail, [next, ..] if *next > b' ' && *next != b'/') =>
            {
                continue;
            }
            b'/' => {
                let Some(width) = comment(here) else { continue };
                rest = &here[width..];
            }
            b'r' if !matches!(tail, [b'"' | b'#', ..]) => continue,
            b'"' | b'\'' | b'r' => {
                let at = source.len() - here.len();
                rest = &here[literal(source, at).unwrap_or(1)..];
                continue;
            }
            b' ' | b'\t' | b'\n' | b'\r' | 0x0c => {}
            _ => continue,
        }
        append_run(&mut out, &run[..run.len() - here.len()]);
        while let [b' ', more @ ..] = rest {
            rest = more;
        }
        run = rest;
    }
    append_run(&mut out, run);
    out
}

fn append_run(out: &mut Vec<u8>, run: &[u8]) {
    if !run.is_empty() {
        if !out.is_empty() {
            out.push(b' ');
        }
        out.extend_from_slice(run);
    }
}

/// The width of the comment `text` starts with: a line comment through its line, a block comment through its
/// matching close (block comments nest).
fn comment(text: &[u8]) -> Option<usize> {
    if text.starts_with(b"//") {
        return Some(text.iter().position(|&b| b == b'\n').unwrap_or(text.len()));
    }
    if !text.starts_with(b"/*") {
        return None;
    }
    let (mut depth, mut at) = (0usize, 0);
    while at < text.len() {
        if text[at..].starts_with(b"/*") {
            (depth, at) = (depth + 1, at + DELIMITER_WIDTH);
        } else if text[at..].starts_with(b"*/") {
            (depth, at) = (depth - 1, at + DELIMITER_WIDTH);
            if depth == 0 {
                return Some(at);
            }
        } else {
            at += 1;
        }
    }
    Some(text.len())
}

/// The width of the string, raw string or character literal at `at` of `source`, if one starts there.
fn literal(source: &[u8], at: usize) -> Option<usize> {
    let text = &source[at..];
    let ident = |i: usize| source[i].is_ascii_alphanumeric() || source[i] == b'_';
    let prefix_free = at == 0
        || !ident(at - 1)
        || (source[at - 1] == b'b'
            && (at < BYTE_PREFIX_LOOKBEHIND || !ident(at - BYTE_PREFIX_LOOKBEHIND)));
    match text[0] {
        b'"' => Some(escaped(text, b'"')),
        b'\'' => character(text),
        b'r' if prefix_free => raw(text),
        _ => None,
    }
}

/// The width of the literal `text` starts with, closed by the first unescaped `close` past its opening byte.
fn escaped(text: &[u8], close: u8) -> usize {
    let mut at = 1;
    while at < text.len() {
        match text[at] {
            b'\\' => at += ESCAPE_WIDTH,
            byte if byte == close => return at + 1,
            _ => at += 1,
        }
    }
    text.len()
}

/// The width of the character literal `text` starts with (`'a'`, `'\n'`, `'é'`); `None` for a lifetime (`'a`).
fn character(text: &[u8]) -> Option<usize> {
    if text.get(1) == Some(&b'\\') {
        return Some(escaped(text, b'\''));
    }
    let width = utf8_width(*text.get(1)?);
    (text.get(1 + width) == Some(&b'\'')).then_some(CHAR_QUOTES_WIDTH + width)
}

/// The byte width of the UTF-8 sequence that starts with `lead`.
fn utf8_width(lead: u8) -> usize {
    match lead {
        byte if byte < UTF8_LEAD_LIMIT => 1,
        byte if byte >= UTF8_FOUR_BYTE_LEAD => UTF8_FOUR_BYTES,
        byte if byte >= UTF8_THREE_BYTE_LEAD => UTF8_THREE_BYTES,
        _ => UTF8_TWO_BYTES,
    }
}

/// The width of the raw string `text` starts with (`r"…"`, `r#"…"#`); `None` where `r` starts no raw string.
fn raw(text: &[u8]) -> Option<usize> {
    let hashes = text[1..].iter().take_while(|&&b| b == b'#').count();
    if text.get(1 + hashes) != Some(&b'"') {
        return None;
    }
    let close: Vec<u8> = std::iter::once(b'"')
        .chain(std::iter::repeat_n(b'#', hashes))
        .collect();
    let body = RAW_OPEN_WIDTH + hashes;
    let end = text[body..]
        .windows(close.len())
        .position(|window| window == close.as_slice())?;
    Some(body + end + close.len())
}
