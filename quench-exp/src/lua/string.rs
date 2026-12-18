//! Short string literals: `"..."` and `'...'` with Lua 5.4's escapes, decoded into the lexer's
//! `buf`. An error quotes what Lua's buffer holds: the delimiter, the bytes decoded so far and the
//! raw escape up to the offending byte.

use super::lex::{Lexer, STRING_STOP, Tok, is_digit, is_xdigit};

/// The largest byte a decimal escape `\ddd` may name.
const DECIMAL_ESCAPE_MAX: u32 = u8::MAX as u32;
const DECIMAL_ESCAPE_DIGITS: usize = 3;
const HEX_ESCAPE_DIGITS: usize = 2;
const HEX_RADIX: u32 = 16;
const HEX_DIGIT_BITS: u32 = HEX_RADIX.trailing_zeros();
const DECIMAL_RADIX: u32 = 10;
/// `\u{...}` accepts code points up to 2^31 - 1, encoded in Lua's extended UTF-8 (up to 6 bytes).
const UTF8_ESCAPE_MAX: u32 = 0x7FFF_FFFF;
const UTF8_ONE_BYTE_LIMIT: u32 = 0x80;
const UTF8_CONT_BITS: u32 = 6;
const UTF8_CONT_MASK: u32 = (1 << UTF8_CONT_BITS) - 1;
const UTF8_CONT_TAG: u8 = 0x80;
const UTF8_MAX_BYTES: usize = 6;

fn simple_escape(c: u8) -> Option<u8> {
    Some(match c {
        b'a' => 0x07,
        b'b' => 0x08,
        b'f' => 0x0c,
        b'n' => b'\n',
        b'r' => b'\r',
        b't' => b'\t',
        b'v' => 0x0b,
        b'\\' | b'"' | b'\'' => c,
        _ => return None,
    })
}

fn digit_value(c: u8) -> u32 {
    (c as char).to_digit(HEX_RADIX).unwrap_or(0)
}

/// Lua's `luaO_utf8esc`: the continuation bytes are written last-first, then the lead byte
/// carries the length marker and the bits left.
fn push_utf8(buf: &mut Vec<u8>, mut x: u32) {
    if x < UTF8_ONE_BYTE_LIMIT {
        buf.push(x as u8);
        return;
    }
    let mut tail = [0u8; UTF8_MAX_BYTES];
    let mut n = 0;
    let mut first_max = UTF8_CONT_MASK;
    loop {
        tail[n] = UTF8_CONT_TAG | (x & UTF8_CONT_MASK) as u8;
        n += 1;
        x >>= UTF8_CONT_BITS;
        first_max >>= 1;
        if x <= first_max {
            break;
        }
    }
    buf.push(((!first_max << 1) | x) as u8);
    buf.extend(tail[..n].iter().rev());
}

impl Lexer<'_> {
    pub(super) fn string(&mut self, delim: u8) -> Result<Tok, String> {
        self.buf.clear();
        self.pos += 1;
        loop {
            let run = self.run_until(STRING_STOP);
            self.buf.extend_from_slice(run);
            match self.src.get(self.pos) {
                None => return Err(self.error_eof("unfinished string")),
                Some(&b'\\') => self.escape()?,
                Some(&c) if c == delim => {
                    self.pos += 1;
                    return Ok(Tok::Str);
                }
                Some(&c) if c == b'"' || c == b'\'' => {
                    self.pos += 1;
                    self.buf.push(c);
                }
                Some(_) => return Err(self.string_error(self.pos, self.pos, "unfinished string")),
            }
        }
    }

    /// The message for a bad string: the delimiter, the decoded bytes and the raw `src[esc..end]`.
    fn string_error(&self, esc: usize, end: usize, msg: &str) -> String {
        let mut text = Vec::with_capacity(1 + self.buf.len() + end - esc);
        text.push(self.src[self.start]);
        text.extend_from_slice(&self.buf);
        text.extend_from_slice(&self.src[esc..end]);
        self.error(msg, super::lex::Near::Text(&text))
    }

    /// Lua's `esccheck`: a failed escape quotes itself through the offending byte, if any.
    fn check(&self, ok: bool, esc: usize, msg: &str) -> Result<(), String> {
        if ok {
            Ok(())
        } else {
            Err(self.string_error(esc, (self.pos + 1).min(self.src.len()), msg))
        }
    }

    /// At `\`: decodes one escape into `buf`.
    fn escape(&mut self) -> Result<(), String> {
        let esc = self.pos;
        self.pos += 1;
        let c = self.at(self.pos);
        if let Some(b) = simple_escape(c) {
            self.pos += 1;
            self.buf.push(b);
            return Ok(());
        }
        match c {
            b'\n' | b'\r' => {
                self.newline();
                self.buf.push(b'\n');
            }
            b'x' => self.hex_escape(esc)?,
            b'z' => self.skip_space(),
            b'u' => self.utf8_escape(esc)?,
            _ if self.pos >= self.src.len() => {}
            _ => {
                self.check(is_digit(c), esc, "invalid escape sequence")?;
                self.decimal_escape(esc)?;
            }
        }
        Ok(())
    }

    fn hex_escape(&mut self, esc: usize) -> Result<(), String> {
        let mut r = 0;
        for _ in 0..HEX_ESCAPE_DIGITS {
            self.pos += 1;
            self.check(
                is_xdigit(self.at(self.pos)),
                esc,
                "hexadecimal digit expected",
            )?;
            r = r * HEX_RADIX + digit_value(self.at(self.pos));
        }
        self.pos += 1;
        self.buf.push(r as u8);
        Ok(())
    }

    fn decimal_escape(&mut self, esc: usize) -> Result<(), String> {
        let mut r = 0;
        for _ in 0..DECIMAL_ESCAPE_DIGITS {
            let c = self.at(self.pos);
            if !is_digit(c) {
                break;
            }
            r = r * DECIMAL_RADIX + digit_value(c);
            self.pos += 1;
        }
        self.check(r <= DECIMAL_ESCAPE_MAX, esc, "decimal escape too large")?;
        self.buf.push(r as u8);
        Ok(())
    }

    /// `\z`: skips the following white space, line breaks included.
    fn skip_space(&mut self) {
        self.pos += 1;
        loop {
            match self.at(self.pos) {
                b'\n' | b'\r' => self.newline(),
                b' ' | b'\t' | 0x0b | 0x0c => self.pos += 1,
                _ => return,
            }
        }
    }

    fn utf8_escape(&mut self, esc: usize) -> Result<(), String> {
        self.pos += 1;
        self.check(self.at(self.pos) == b'{', esc, "missing '{'")?;
        self.pos += 1;
        self.check(
            is_xdigit(self.at(self.pos)),
            esc,
            "hexadecimal digit expected",
        )?;
        let mut r = digit_value(self.at(self.pos));
        self.pos += 1;
        while is_xdigit(self.at(self.pos)) {
            self.check(
                r <= UTF8_ESCAPE_MAX >> HEX_DIGIT_BITS,
                esc,
                "UTF-8 value too large",
            )?;
            r = r * HEX_RADIX + digit_value(self.at(self.pos));
            self.pos += 1;
        }
        self.check(self.at(self.pos) == b'}', esc, "missing '}'")?;
        self.pos += 1;
        push_utf8(&mut self.buf, r);
        Ok(())
    }
}
