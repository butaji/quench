//! Lua 5.1 lexical grammar (manual §2.1): names, keywords, numerals, long brackets,
//! strings as byte sequences and the operator set (with the 5.3 `//` and bitwise lexemes).

use crate::Error;

/// Bytes in a two-character lexeme: a comment or long-bracket delimiter, the `0x` prefix,
/// an exponent sign.
const PAIR_LEN: usize = 2;

/// The control bytes `\a`, `\b`, `\f`, `\v` name and whitespace skipping meets.
const BELL: u8 = 7;
const BACKSPACE: u8 = 8;
const VERTICAL_TAB: u8 = 11;
const FORM_FEED: u8 = 12;

/// A token; strings are bytes, as Lua strings are.
#[derive(Clone, Debug, PartialEq)]
pub enum Tok {
    Name(String),
    Str(Vec<u8>),
    Num(f64),
    /// A keyword or operator, spelled as in the source.
    Sym(&'static str),
    Eof,
}

/// A token with the line it starts on and its source bytes (`start..end`), which messages quote.
#[derive(Clone, Debug)]
pub struct Token {
    pub tok: Tok,
    pub line: u32,
    pub start: usize,
    pub end: usize,
}

/// Source bytes as message text: one char per byte, as the library's strings hold them.
pub fn byte_text(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| char::from(b)).collect()
}

const KEYWORDS: [&str; 22] = [
    "and", "break", "do", "else", "elseif", "end", "false", "for", "function", "goto", "if",
    "in", "local", "nil", "not", "or", "repeat", "return", "then", "true", "until", "while",
];

/// Operators, longest first so that maximal munch is a prefix scan.
const OPERATORS: [&str; 33] = [
    "...", "..", "==", "~=", "<=", ">=", "<<", ">>", "//", "::", "+", "-", "*", "/", "%", "^",
    "#", "&", "~", "|", "<", ">", "=", "(", ")", "{", "}", "[", "]", ";", ":", ",", ".",
];

struct Lexer<'a> {
    src: &'a [u8],
    pos: usize,
    line: u32,
}

/// Split `src` into tokens, ending with `Tok::Eof`.
pub fn tokenize(src: &[u8]) -> Result<Vec<Token>, Error> {
    let mut lexer = Lexer { src, pos: 0, line: 1 };
    if src.starts_with(b"#") {
        lexer.skip_line();
    }
    let mut tokens = Vec::new();
    loop {
        lexer.skip_space()?;
        let (line, start) = (lexer.line, lexer.pos);
        let tok = lexer.next_tok()?;
        let last = tok == Tok::Eof;
        tokens.push(Token { tok, line, start, end: lexer.pos });
        if last {
            return Ok(tokens);
        }
    }
}

impl Lexer<'_> {
    fn peek(&self, offset: usize) -> u8 {
        self.src.get(self.pos + offset).copied().unwrap_or(0)
    }

    /// An error at the byte the lexer is looking at.
    fn error(&self, message: &str) -> Error {
        Error::settled(self.line, message.to_owned(), self.pos + 1)
    }

    /// `llex.c` `inclinenumber`: one newline (`\n`, `\r`, `\n\r` or `\r\n`), counted.
    fn newline(&mut self) {
        let first = self.peek(0);
        self.pos += 1;
        let second = self.peek(0);
        if matches!(second, b'\n' | b'\r') && second != first {
            self.pos += 1;
        }
        self.line += 1;
    }

    fn skip_line(&mut self) {
        while self.pos < self.src.len() && !matches!(self.peek(0), b'\n' | b'\r') {
            self.pos += 1;
        }
    }

    fn skip_space(&mut self) -> Result<(), Error> {
        loop {
            match self.peek(0) {
                b'\n' | b'\r' => self.newline(),
                b' ' | b'\t' | VERTICAL_TAB | FORM_FEED => self.pos += 1,
                b'-' if self.peek(1) == b'-' => self.skip_comment()?,
                _ => return Ok(()),
            }
        }
    }

    fn skip_comment(&mut self) -> Result<(), Error> {
        self.pos += PAIR_LEN;
        if self.peek(0) == b'[' {
            if let Some(level) = self.long_bracket_level() {
                self.long_string(level)?;
                return Ok(());
            }
        }
        self.skip_line();
        Ok(())
    }

    fn next_tok(&mut self) -> Result<Tok, Error> {
        let c = self.peek(0);
        if self.pos >= self.src.len() {
            return Ok(Tok::Eof);
        }
        if c.is_ascii_alphabetic() || c == b'_' {
            return Ok(self.name());
        }
        if c.is_ascii_digit() || (c == b'.' && self.peek(1).is_ascii_digit()) {
            return self.number();
        }
        match c {
            b'"' | b'\'' => self.short_string(c),
            b'[' => match self.long_bracket_level() {
                Some(level) => Ok(Tok::Str(self.long_string(level)?)),
                None => self.operator(),
            },
            _ => self.operator(),
        }
    }

    fn name(&mut self) -> Tok {
        let start = self.pos;
        while self.peek(0).is_ascii_alphanumeric() || self.peek(0) == b'_' {
            self.pos += 1;
        }
        let text = std::str::from_utf8(&self.src[start..self.pos]).unwrap_or_default();
        match KEYWORDS.iter().find(|keyword| **keyword == text) {
            Some(keyword) => Tok::Sym(keyword),
            None => Tok::Name(text.to_owned()),
        }
    }

    fn operator(&mut self) -> Result<Tok, Error> {
        let rest = &self.src[self.pos..];
        let op = OPERATORS
            .iter()
            .find(|op| rest.starts_with(op.as_bytes()))
            .ok_or_else(|| self.error(&format!("unexpected symbol near '{}'", byte_text(&rest[..1]))))?;
        self.pos += op.len();
        Ok(Tok::Sym(op))
    }

    fn number(&mut self) -> Result<Tok, Error> {
        let start = self.pos;
        let hex = self.peek(0) == b'0' && matches!(self.peek(1), b'x' | b'X');
        if hex {
            self.pos += PAIR_LEN;
        }
        loop {
            let c = self.peek(0);
            let exponent = if hex { b"pP" } else { b"eE" };
            if exponent.contains(&c) && matches!(self.peek(1), b'+' | b'-') {
                self.pos += PAIR_LEN;
            } else if c.is_ascii_alphanumeric() || c == b'.' {
                self.pos += 1;
            } else {
                break;
            }
        }
        let text = std::str::from_utf8(&self.src[start..self.pos]).unwrap_or_default();
        crate::number::parse_numeral(text)
            .map(Tok::Num)
            .ok_or_else(|| self.error("malformed number"))
    }

    /// The level of a long bracket opening at `pos` (`[`, `=`*, `[`), if one opens there.
    fn long_bracket_level(&self) -> Option<usize> {
        let level = self.src[self.pos + 1..].iter().take_while(|c| **c == b'=').count();
        (self.peek(level + 1) == b'[').then_some(level)
    }

    fn long_string(&mut self, level: usize) -> Result<Vec<u8>, Error> {
        self.pos += level + PAIR_LEN;
        if matches!(self.peek(0), b'\n' | b'\r') {
            self.newline();
        }
        let mut text = Vec::new();
        loop {
            match self.peek(0) {
                _ if self.pos >= self.src.len() => return Err(self.error("unfinished long string")),
                b']' if self.closes_long(level) => {
                    self.pos += level + PAIR_LEN;
                    return Ok(text);
                }
                b'\n' | b'\r' => {
                    self.newline();
                    text.push(b'\n');
                }
                c => {
                    text.push(c);
                    self.pos += 1;
                }
            }
        }
    }

    fn closes_long(&self, level: usize) -> bool {
        (1..=level).all(|offset| self.peek(offset) == b'=') && self.peek(level + 1) == b']'
    }

    fn short_string(&mut self, quote: u8) -> Result<Tok, Error> {
        self.pos += 1;
        let mut bytes = Vec::new();
        loop {
            let c = self.peek(0);
            match c {
                _ if self.pos >= self.src.len() || c == b'\n' || c == b'\r' => {
                    return Err(self.error("unfinished string"))
                }
                _ if c == quote => {
                    self.pos += 1;
                    return Ok(Tok::Str(bytes));
                }
                b'\\' => self.escape(&mut bytes)?,
                _ => {
                    bytes.push(c);
                    self.pos += 1;
                }
            }
        }
    }

    fn escape(&mut self, bytes: &mut Vec<u8>) -> Result<(), Error> {
        self.pos += 1;
        if matches!(self.peek(0), b'\n' | b'\r') {
            self.newline();
            bytes.push(b'\n');
            return Ok(());
        }
        let c = self.peek(0);
        self.pos += 1;
        match simple_escape(c) {
            Some(byte) => bytes.push(byte),
            None => self.numeric_escape(c, bytes)?,
        }
        Ok(())
    }

    fn numeric_escape(&mut self, c: u8, bytes: &mut Vec<u8>) -> Result<(), Error> {
        /// The radixes and digit counts of `\x` and `\ddd` escapes.
        const HEX_RADIX: u32 = 16;
        const HEX_ESCAPE_DIGITS: usize = 2;
        const DECIMAL_RADIX: u32 = 10;
        /// Decimal digits after the first in a `\ddd` escape, which has three at most.
        const DECIMAL_ESCAPE_TAIL: usize = 2;
        match c {
            b'x' => {
                let text = self.src.get(self.pos..self.pos + HEX_ESCAPE_DIGITS).unwrap_or_default();
                let value = std::str::from_utf8(text).ok().and_then(|t| u8::from_str_radix(t, HEX_RADIX).ok());
                bytes.push(value.ok_or_else(|| self.error("hexadecimal digit expected"))?);
                self.pos += HEX_ESCAPE_DIGITS;
            }
            b'z' => {
                while self.peek(0).is_ascii_whitespace() {
                    self.line += u32::from(self.peek(0) == b'\n');
                    self.pos += 1;
                }
            }
            b'0'..=b'9' => {
                let mut value = u32::from(c - b'0');
                for _ in 0..DECIMAL_ESCAPE_TAIL {
                    if !self.peek(0).is_ascii_digit() {
                        break;
                    }
                    value = value * DECIMAL_RADIX + u32::from(self.peek(0) - b'0');
                    self.pos += 1;
                }
                bytes.push(u8::try_from(value).map_err(|_| self.error("escape too large"))?);
            }
            _ => return Err(self.error("invalid escape sequence")),
        }
        Ok(())
    }
}

/// The byte a single-character escape (`\n`, `\\`, `\"`, `\a`…) stands for, if it is one.
fn simple_escape(c: u8) -> Option<u8> {
    let byte = match c {
        b'n' => b'\n',
        b't' => b'\t',
        b'r' => b'\r',
        b'a' => BELL,
        b'b' => BACKSPACE,
        b'f' => FORM_FEED,
        b'v' => VERTICAL_TAB,
        b'\\' | b'"' | b'\'' => c,
        _ => return None,
    };
    Some(byte)
}
