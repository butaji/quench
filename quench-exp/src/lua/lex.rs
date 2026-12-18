//! The Lua 5.4 lexer: bytes in, one current token out. A token's payload lives in the lexer (a span
//! of the source for names and numerals, `buf` for a string's decoded bytes, `int`/`float` for a
//! numeral's value), so scanning allocates nothing; the parser copies out what a tree keeps.

use super::num::{self, Num};

#[rustfmt::skip]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tok {
    Eof, Name, Str, Int, Float,
    And, Break, Do, Else, Elseif, End, False, For, Function, Goto, If, In, Local, Nil, Not, Or,
    Repeat, Return, Then, True, Until, While,
    Plus, Minus, Star, Slash, DSlash, Percent, Caret, Hash, Amp, Tilde, Pipe, Shl, Shr,
    Eq, Ne, Le, Ge, Lt, Gt, Assign, LParen, RParen, LBrace, RBrace, LBracket, RBracket,
    DColon, Semi, Colon, Comma, Dot, Concat, Dots,
    /// A byte that starts no Lua token; the parser rejects it as an unexpected symbol.
    Char,
}

/// How a fixed token reads in a message; `None` for the tokens whose text is their source span.
#[rustfmt::skip]
pub fn fixed_text(t: Tok) -> Option<&'static str> {
    use Tok::*;
    Some(match t {
        Eof | Name | Str | Int | Float | Char => return None,
        And => "and", Break => "break", Do => "do", Else => "else", Elseif => "elseif",
        End => "end", False => "false", For => "for", Function => "function", Goto => "goto",
        If => "if", In => "in", Local => "local", Nil => "nil", Not => "not", Or => "or",
        Repeat => "repeat", Return => "return", Then => "then", True => "true",
        Until => "until", While => "while",
        Plus => "+", Minus => "-", Star => "*", Slash => "/", DSlash => "//", Percent => "%",
        Caret => "^", Hash => "#", Amp => "&", Tilde => "~", Pipe => "|", Shl => "<<",
        Shr => ">>", Eq => "==", Ne => "~=", Le => "<=", Ge => ">=", Lt => "<", Gt => ">",
        Assign => "=", LParen => "(", RParen => ")", LBrace => "{", RBrace => "}",
        LBracket => "[", RBracket => "]", DColon => "::", Semi => ";", Colon => ":",
        Comma => ",", Dot => ".", Concat => "..", Dots => "...",
    })
}

/// How the end of input reads in a message (Lua prints it unquoted).
pub const EOF_TEXT: &str = "<eof>";

const ALPHA: u8 = 1;
const DIGIT: u8 = 2;
const XDIGIT: u8 = 4;
/// The bytes a short string's plain run stops at: escapes, line breaks and both delimiters.
pub const STRING_STOP: u8 = 8;
/// Line breaks, where comments end and long strings count lines.
const LINE_BREAK: u8 = 16;
/// The bytes a long bracket's plain run stops at.
const LONG_STOP: u8 = 32;

const fn classes() -> [u8; 256] {
    let mut t = [0u8; 256];
    let mut i = 0;
    while i < t.len() {
        let c = i as u8;
        if c.is_ascii_alphabetic() || c == b'_' {
            t[i] |= ALPHA;
        }
        if c.is_ascii_digit() {
            t[i] |= DIGIT;
        }
        if c.is_ascii_hexdigit() {
            t[i] |= XDIGIT;
        }
        if matches!(c, b'\\' | b'"' | b'\'' | b'\n' | b'\r') {
            t[i] |= STRING_STOP;
        }
        if matches!(c, b'\n' | b'\r') {
            t[i] |= LINE_BREAK | LONG_STOP;
        }
        if c == b']' {
            t[i] |= LONG_STOP;
        }
        i += 1;
    }
    t
}

static CLASS: [u8; 256] = classes();

pub fn is(c: u8, class: u8) -> bool {
    CLASS[c as usize] & class != 0
}

pub fn is_digit(c: u8) -> bool {
    is(c, DIGIT)
}

pub fn is_xdigit(c: u8) -> bool {
    is(c, XDIGIT)
}

/// The longest keyword ("function"); longer names skip the keyword match.
const KEYWORD_MAX: usize = 8;

#[rustfmt::skip]
fn keyword(s: &[u8]) -> Option<Tok> {
    use Tok::*;
    Some(match s {
        b"and" => And, b"break" => Break, b"do" => Do, b"else" => Else, b"elseif" => Elseif,
        b"end" => End, b"false" => False, b"for" => For, b"function" => Function,
        b"goto" => Goto, b"if" => If, b"in" => In, b"local" => Local, b"nil" => Nil,
        b"not" => Not, b"or" => Or, b"repeat" => Repeat, b"return" => Return,
        b"then" => Then, b"true" => True, b"until" => Until, b"while" => While,
        _ => return None,
    })
}

#[rustfmt::skip]
fn symbol2(a: u8, b: u8) -> Option<Tok> {
    use Tok::*;
    Some(match (a, b) {
        (b'/', b'/') => DSlash, (b'=', b'=') => Eq, (b'~', b'=') => Ne, (b'<', b'=') => Le,
        (b'>', b'=') => Ge, (b'<', b'<') => Shl, (b'>', b'>') => Shr, (b':', b':') => DColon,
        (b'.', b'.') => Concat,
        _ => return None,
    })
}

#[rustfmt::skip]
fn symbol1(c: u8) -> Tok {
    use Tok::*;
    match c {
        b'+' => Plus, b'-' => Minus, b'*' => Star, b'/' => Slash, b'%' => Percent,
        b'^' => Caret, b'#' => Hash, b'&' => Amp, b'~' => Tilde, b'|' => Pipe, b'<' => Lt,
        b'>' => Gt, b'=' => Assign, b'(' => LParen, b')' => RParen, b'{' => LBrace,
        b'}' => RBrace, b'[' => LBracket, b']' => RBracket, b';' => Semi, b':' => Colon,
        b',' => Comma, b'.' => Dot,
        _ => Char,
    }
}

/// The scanning position: what a one-token lookahead saves and restores.
#[derive(Clone, Copy)]
pub struct Cursor {
    pos: usize,
    line: u32,
    tok: Tok,
    start: usize,
    end: usize,
}

pub struct Lexer<'a> {
    pub src: &'a [u8],
    pub chunk: &'a str,
    pub pos: usize,
    /// The current line: where the current token ends, as Lua's `linenumber`.
    pub line: u32,
    pub tok: Tok,
    /// The current token's source span.
    pub start: usize,
    pub end: usize,
    pub int: i64,
    pub float: f64,
    /// A string token's decoded bytes.
    pub buf: Vec<u8>,
}

/// What an error message quotes after "near".
pub enum Near<'b> {
    Token,
    Text(&'b [u8]),
    Nothing,
}

impl<'a> Lexer<'a> {
    pub fn new(src: &'a [u8], chunk: &'a str) -> Self {
        Lexer {
            src,
            chunk,
            pos: 0,
            line: 1,
            tok: Tok::Eof,
            start: 0,
            end: 0,
            int: 0,
            float: 0.0,
            buf: Vec::new(),
        }
    }

    pub fn at(&self, p: usize) -> u8 {
        self.src.get(p).copied().unwrap_or(0)
    }

    fn cur(&self) -> u8 {
        self.at(self.pos)
    }

    /// Steps to the next byte of `class` (or the end) and returns the bytes passed over.
    pub fn run_until(&mut self, class: u8) -> &'a [u8] {
        let from = self.pos;
        let rest = &self.src[from..];
        self.pos = from
            + rest
                .iter()
                .position(|&c| is(c, class))
                .unwrap_or(rest.len());
        &self.src[from..self.pos]
    }

    pub fn cursor(&self) -> Cursor {
        Cursor {
            pos: self.pos,
            line: self.line,
            tok: self.tok,
            start: self.start,
            end: self.end,
        }
    }

    pub fn restore(&mut self, c: Cursor) {
        (self.pos, self.line, self.tok, self.start, self.end) =
            (c.pos, c.line, c.tok, c.start, c.end);
    }

    pub fn span(&self) -> &'a [u8] {
        &self.src[self.start..self.end]
    }

    /// `chunk:line: msg near 'what'`, Lua's `luaX_syntaxerror` format.
    pub fn error(&self, msg: &str, near: Near) -> String {
        let text = match near {
            Near::Nothing => return format!("{}:{}: {}", self.chunk, self.line, msg),
            Near::Text(t) => t,
            Near::Token => match (self.tok, fixed_text(self.tok)) {
                (Tok::Eof, _) => {
                    return format!("{}:{}: {} near {}", self.chunk, self.line, msg, EOF_TEXT);
                }
                (_, Some(f)) => f.as_bytes(),
                (Tok::Char, None) if self.span()[0] < b' ' => {
                    return format!(
                        "{}:{}: {} near '<\\{}>'",
                        self.chunk,
                        self.line,
                        msg,
                        self.span()[0]
                    );
                }
                _ => self.span(),
            },
        };
        format!(
            "{}:{}: {} near '{}'",
            self.chunk,
            self.line,
            msg,
            String::from_utf8_lossy(text)
        )
    }

    /// An error at the token being scanned, quoting its source so far.
    pub fn error_here(&self, msg: &str) -> String {
        self.error(
            msg,
            Near::Text(&self.src[self.start..self.pos.min(self.src.len())]),
        )
    }

    pub fn error_eof(&self, msg: &str) -> String {
        format!("{}:{}: {} near {}", self.chunk, self.line, msg, EOF_TEXT)
    }

    /// Steps over a line break: `\n`, `\r`, `\r\n` or `\n\r` count once.
    pub fn newline(&mut self) {
        let c = self.cur();
        self.pos += 1;
        let d = self.cur();
        if (d == b'\n' || d == b'\r') && d != c {
            self.pos += 1;
        }
        self.line += 1;
    }

    pub fn next(&mut self) -> Result<(), String> {
        let tok = self.scan()?;
        self.tok = tok;
        self.end = self.pos;
        Ok(())
    }

    fn scan(&mut self) -> Result<Tok, String> {
        loop {
            self.start = self.pos;
            let Some(&c) = self.src.get(self.pos) else {
                return Ok(Tok::Eof);
            };
            match c {
                b'\n' | b'\r' => self.newline(),
                b' ' | b'\t' | 0x0b | 0x0c => self.pos += 1,
                b'-' if self.at(self.pos + 1) == b'-' => self.comment()?,
                _ => return self.token(c),
            }
        }
    }

    fn token(&mut self, c: u8) -> Result<Tok, String> {
        if is(c, ALPHA) {
            return Ok(self.name());
        }
        if is(c, DIGIT) || (c == b'.' && is(self.at(self.pos + 1), DIGIT)) {
            return self.number();
        }
        match c {
            b'"' | b'\'' => return self.string(c),
            b'[' => return self.bracket(),
            b'.' if self.at(self.pos + 1) == b'.' && self.at(self.pos + 2) == b'.' => {
                self.pos += 3;
                return Ok(Tok::Dots);
            }
            _ => {}
        }
        if let Some(t) = symbol2(c, self.at(self.pos + 1)) {
            self.pos += 2;
            return Ok(t);
        }
        self.pos += 1;
        Ok(symbol1(c))
    }

    fn name(&mut self) -> Tok {
        let mut p = self.pos + 1;
        while p < self.src.len() && is(self.src[p], ALPHA | DIGIT) {
            p += 1;
        }
        let s = &self.src[self.pos..p];
        self.pos = p;
        if s.len() <= KEYWORD_MAX && s[0].is_ascii_lowercase() {
            return keyword(s).unwrap_or(Tok::Name);
        }
        Tok::Name
    }

    /// Lua's `read_numeral`: takes every byte a numeral may hold, then converts the whole span, so
    /// `3x` or `1..2` is one malformed numeral rather than two tokens.
    fn number(&mut self) -> Result<Tok, String> {
        let mut p = self.pos;
        let mut expo = *b"Ee";
        if self.at(p) == b'0' && matches!(self.at(p + 1), b'x' | b'X') {
            expo = *b"Pp";
            p += 2;
        }
        loop {
            let c = self.at(p);
            if expo.contains(&c) {
                p += 1 + usize::from(matches!(self.at(p + 1), b'+' | b'-'));
            } else if is(c, XDIGIT) || c == b'.' {
                p += 1;
            } else {
                break;
            }
        }
        if is(self.at(p), ALPHA) {
            p += 1;
        }
        self.pos = p;
        match num::convert(&self.src[self.start..p]) {
            Some(Num::Int(i)) => {
                self.int = i;
                Ok(Tok::Int)
            }
            Some(Num::Float(f)) => {
                self.float = f;
                Ok(Tok::Float)
            }
            None => Err(self.error_here("malformed number")),
        }
    }

    /// `[`, or a long string `[==[ ... ]==]`.
    fn bracket(&mut self) -> Result<Tok, String> {
        match self.long_open() {
            Some(level) => {
                self.long_body(level, true)?;
                Ok(Tok::Str)
            }
            None if self.at(self.pos + 1) == b'=' => {
                let mut p = self.pos + 1;
                while self.at(p) == b'=' {
                    p += 1;
                }
                self.pos = p;
                Err(self.error_here("invalid long string delimiter"))
            }
            None => {
                self.pos += 1;
                Ok(Tok::LBracket)
            }
        }
    }

    /// At `[`: the level of a well-formed long bracket `[=*[` (and steps over it), else `None`.
    fn long_open(&mut self) -> Option<usize> {
        let mut p = self.pos + 1;
        while self.at(p) == b'=' {
            p += 1;
        }
        if self.at(p) != b'[' {
            return None;
        }
        let level = p - self.pos - 1;
        self.pos = p + 1;
        Some(level)
    }

    /// After a long bracket's opening: the body up to the matching `]=*]`. A first line break is
    /// dropped and every line break reads as `\n`; `keep` collects the body into `buf`.
    fn long_body(&mut self, level: usize, keep: bool) -> Result<(), String> {
        let first_line = self.line;
        self.buf.clear();
        if matches!(self.cur(), b'\n' | b'\r') {
            self.newline();
        }
        loop {
            let run = self.run_until(LONG_STOP);
            if keep {
                self.buf.extend_from_slice(run);
            }
            match self.src.get(self.pos) {
                None => {
                    let what = if keep { "string" } else { "comment" };
                    return Err(self.error_eof(&format!(
                        "unfinished long {what} (starting at line {first_line})"
                    )));
                }
                Some(b']') if self.long_closes(level) => return Ok(()),
                Some(b']') => {
                    self.pos += 1;
                    if keep {
                        self.buf.push(b']');
                    }
                }
                Some(_) => {
                    self.newline();
                    if keep {
                        self.buf.push(b'\n');
                    }
                }
            }
        }
    }

    /// At `]`: whether `]=*]` of `level` closes here (and steps over it).
    fn long_closes(&mut self, level: usize) -> bool {
        let close = self.pos + 1 + level;
        if self.at(close) != b']' || !self.src[self.pos + 1..close].iter().all(|&c| c == b'=') {
            return false;
        }
        self.pos = close + 1;
        true
    }

    /// At `--`: a long comment `--[==[ ... ]==]` or a comment to the end of the line.
    fn comment(&mut self) -> Result<(), String> {
        self.pos += 2;
        if self.cur() == b'['
            && let Some(level) = self.long_open()
        {
            return self.long_body(level, false);
        }
        self.run_until(LINE_BREAK);
        Ok(())
    }
}
