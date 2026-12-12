//! Short and long string literal scanning and Lua 5.4 escape decoding.

use super::numbers::{HEX_BASE, hex_nibble};
use crate::ast::Span;

const MAX_DECIMAL_ESCAPE: u32 = 255;
const MAX_UNICODE_ESCAPE: u32 = 0x7FFF_FFFF;
const NEWLINE_PAIR_LEN: usize = 2;
const BRACKET_BOOKEND_LEN: usize = 2;
const HEX_HIGH_NIBBLE_SHIFT: u8 = 4;
const DEC_ESCAPE_MAX_DIGITS: u8 = 3;
const DEC_ESCAPE_RADIX: u32 = 10;
const ASCII_UPPER_BOUND: u32 = 0x80;
const MAX_EXTENDED_UTF8_LEN: usize = 6;
const UTF8_CONT_TAG: u8 = 0x80;
const UTF8_CONT_MASK: u32 = 0x3F;
const UTF8_PAYLOAD_BITS: u32 = 6;
const UTF8_HEADER_LIMITS: &[(u32, u8, usize)] = &[
    (0x800, 0xC0, 2),
    (0x1_0000, 0xE0, 3),
    (0x20_0000, 0xF0, 4),
    (0x400_0000, 0xF8, 5),
];
const UTF8_6BYTE_HEADER: (u8, usize) = (0xFC, 6);
const SIMPLE_ESCAPES: &[(u8, u8)] = &[
    (b'a', 0x07),
    (b'b', 0x08),
    (b'f', 0x0C),
    (b'n', b'\n'),
    (b'r', b'\r'),
    (b't', b'\t'),
    (b'v', 0x0B),
    (b'\\', b'\\'),
    (b'"', b'"'),
    (b'\'', b'\''),
];

pub(super) struct Cursor<'a> {
    pub(super) bytes: &'a [u8],
    pub(super) pos: usize,
    pub(super) line: u32,
    pub(super) col: u32,
}

impl<'a> Cursor<'a> {
    pub(super) fn new(bytes: &'a [u8]) -> Self {
        Self {
            bytes,
            pos: 0,
            line: 1,
            col: 1,
        }
    }

    pub(super) fn span(&self) -> Span {
        Span {
            offset: self.pos as u32,
            line: self.line,
            col: self.col,
        }
    }

    pub(super) fn peek(&self, offset: usize) -> Option<u8> {
        self.bytes.get(self.pos + offset).copied()
    }

    pub(super) fn bump(&mut self) -> Option<u8> {
        let b = self.bytes.get(self.pos).copied()?;
        self.pos += 1;
        if b == b'\n' {
            self.line += 1;
            self.col = 1;
        } else {
            self.col += 1;
        }
        Some(b)
    }

    pub(super) fn consume_newline(&mut self) -> bool {
        match (self.peek(0), self.peek(1)) {
            (Some(b'\r'), Some(b'\n')) | (Some(b'\n'), Some(b'\r')) => {
                self.pos += NEWLINE_PAIR_LEN;
                self.line += 1;
                self.col = 1;
                true
            }
            (Some(b'\r' | b'\n'), _) => {
                self.pos += 1;
                self.line += 1;
                self.col = 1;
                true
            }
            _ => false,
        }
    }
}

pub(super) fn count_open_equals(cur: &Cursor<'_>) -> Option<usize> {
    if cur.peek(0) != Some(b'[') {
        return None;
    }
    let mut eq = 0;
    while cur.peek(1 + eq) == Some(b'=') {
        eq += 1;
    }
    (cur.peek(1 + eq) == Some(b'[')).then_some(eq)
}

pub(super) fn scan_long_bracket(cur: &mut Cursor<'_>, eq_count: usize) -> Result<Vec<u8>, String> {
    let start_span = cur.span();
    for _ in 0..eq_count + BRACKET_BOOKEND_LEN {
        cur.bump();
    }
    cur.consume_newline();
    let mut out = Vec::new();
    while cur.pos < cur.bytes.len() {
        if matches_closing_bracket(cur, eq_count) {
            for _ in 0..eq_count + BRACKET_BOOKEND_LEN {
                cur.bump();
            }
            return Ok(out);
        }
        if cur.consume_newline() {
            out.push(b'\n');
        } else if let Some(b) = cur.bump() {
            out.push(b);
        }
    }
    Err(format!(
        "{}:{}: unfinished long string/comment",
        start_span.line, start_span.col
    ))
}

fn matches_closing_bracket(cur: &Cursor<'_>, eq_count: usize) -> bool {
    if cur.peek(0) != Some(b']') {
        return false;
    }
    for i in 0..eq_count {
        if cur.peek(1 + i) != Some(b'=') {
            return false;
        }
    }
    cur.peek(1 + eq_count) == Some(b']')
}

pub(super) fn scan_short_string(cur: &mut Cursor<'_>, quote: u8) -> Result<Vec<u8>, String> {
    let start_span = cur.span();
    cur.bump();
    let mut out = Vec::new();
    while let Some(b) = cur.peek(0) {
        if b == quote {
            cur.bump();
            return Ok(out);
        }
        if matches!(b, b'\n' | b'\r') {
            break;
        }
        if b == b'\\' {
            scan_escape(cur, &mut out, start_span)?;
        } else {
            out.push(b);
            cur.bump();
        }
    }
    Err(format!(
        "{}:{}: unfinished string",
        start_span.line, start_span.col
    ))
}

fn scan_escape(cur: &mut Cursor<'_>, out: &mut Vec<u8>, span: Span) -> Result<(), String> {
    cur.bump();
    if cur.consume_newline() {
        out.push(b'\n');
        return Ok(());
    }
    let Some(esc) = cur.peek(0) else {
        return Err(format!("{}:{}: unfinished escape", span.line, span.col));
    };
    if let Some(simple) = simple_escape(esc) {
        cur.bump();
        out.push(simple);
        return Ok(());
    }
    scan_complex_escape(cur, esc, out, span)
}

fn simple_escape(esc: u8) -> Option<u8> {
    SIMPLE_ESCAPES
        .iter()
        .find(|&&(k, _)| k == esc)
        .map(|&(_, v)| v)
}

fn scan_complex_escape(
    cur: &mut Cursor<'_>,
    esc: u8,
    out: &mut Vec<u8>,
    span: Span,
) -> Result<(), String> {
    match esc {
        b'z' => {
            cur.bump();
            while cur.peek(0).is_some_and(|b| b.is_ascii_whitespace()) {
                if !cur.consume_newline() {
                    cur.bump();
                }
            }
            Ok(())
        }
        b'x' => scan_hex_byte_escape(cur, out, span),
        b'u' => scan_unicode_escape(cur, out, span),
        b'0'..=b'9' => scan_dec_escape(cur, out, span),
        _ => Err(format!(
            "{}:{}: invalid escape '\\{}'",
            span.line, span.col, esc as char
        )),
    }
}

fn scan_hex_byte_escape(cur: &mut Cursor<'_>, out: &mut Vec<u8>, span: Span) -> Result<(), String> {
    cur.bump();
    let d1 = cur.bump().filter(u8::is_ascii_hexdigit);
    let d2 = cur.bump().filter(u8::is_ascii_hexdigit);
    match (d1, d2) {
        (Some(a), Some(b)) => {
            out.push((hex_nibble(a) << HEX_HIGH_NIBBLE_SHIFT) | hex_nibble(b));
            Ok(())
        }
        _ => Err(format!("{}:{}: invalid \\x escape", span.line, span.col)),
    }
}

fn scan_dec_escape(cur: &mut Cursor<'_>, out: &mut Vec<u8>, span: Span) -> Result<(), String> {
    let mut val = 0_u32;
    for _ in 0..DEC_ESCAPE_MAX_DIGITS {
        let Some(d) = cur.peek(0).filter(u8::is_ascii_digit) else {
            break;
        };
        cur.bump();
        val = val * DEC_ESCAPE_RADIX + u32::from(d - b'0');
    }
    if val > MAX_DECIMAL_ESCAPE {
        return Err(format!(
            "{}:{}: decimal escape too large",
            span.line, span.col
        ));
    }
    out.push(val as u8);
    Ok(())
}

fn scan_unicode_escape(cur: &mut Cursor<'_>, out: &mut Vec<u8>, span: Span) -> Result<(), String> {
    cur.bump();
    if cur.bump() != Some(b'{') {
        return Err(format!("{}:{}: missing '{{' in \\u", span.line, span.col));
    }
    let mut cp = 0_u32;
    let mut count = 0_usize;
    while let Some(d) = cur.peek(0).filter(u8::is_ascii_hexdigit) {
        cur.bump();
        count += 1;
        cp = cp
            .checked_mul(HEX_BASE)
            .and_then(|v| v.checked_add(u32::from(hex_nibble(d))))
            .filter(|&v| v <= MAX_UNICODE_ESCAPE)
            .ok_or_else(|| format!("{}:{}: UTF-8 value too large", span.line, span.col))?;
    }
    if count == 0 || cur.bump() != Some(b'}') {
        return Err(format!("{}:{}: invalid \\u escape", span.line, span.col));
    }
    push_extended_utf8(out, cp);
    Ok(())
}

pub(crate) fn push_extended_utf8(out: &mut Vec<u8>, cp: u32) {
    if cp < ASCII_UPPER_BOUND {
        out.push(cp as u8);
        return;
    }
    let (mfb, len) = utf8_header(cp);
    let mut buf = [0_u8; MAX_EXTENDED_UTF8_LEN];
    let mut rem = cp;
    for slot in (1..len).rev() {
        buf[slot] = UTF8_CONT_TAG | ((rem & UTF8_CONT_MASK) as u8);
        rem >>= UTF8_PAYLOAD_BITS;
    }
    buf[0] = mfb | (rem as u8);
    out.extend_from_slice(&buf[..len]);
}

fn utf8_header(cp: u32) -> (u8, usize) {
    UTF8_HEADER_LIMITS
        .iter()
        .find(|&&(limit, _, _)| cp < limit)
        .map_or(UTF8_6BYTE_HEADER, |&(_, tag, len)| (tag, len))
}
