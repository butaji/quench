//! A chunk's tokens, structure-of-arrays: the lexer fills them in one pass and the parser reads
//! them by index, so a lookahead saves an index. A token's payload is what the tree keeps of it,
//! already in the store: a name's or string's interned bytes, a numeral's value.
//!
//! The lexer stops at its first error: the last token is then `Tok::Error`, and the parser
//! reports the message when it reaches that token, as Lua's lexer, scanning on demand, would.

use super::lex::{EOF_TEXT, Lexer, Near, Tok, fixed_text};
use crate::block::{Blocks, Ref};

/// Source bytes per token, a typical density: the arrays' first capacity.
const BYTES_PER_TOKEN: usize = 4;

pub struct Tokens<'a> {
    pub src: &'a [u8],
    pub chunk: &'a str,
    pub kind: Vec<Tok>,
    pub start: Vec<u32>,
    pub end: Vec<u32>,
    /// The line where each token ends, Lua's `linenumber` once it is scanned.
    pub line: Vec<u32>,
    pub payload: Vec<Ref>,
    /// The lexer's error: the message of the last token, if it is `Tok::Error`.
    pub error: String,
}

/// `src` lexed into `b`'s store.
pub fn lex<'a>(b: &mut Blocks, src: &'a [u8], chunk: &'a str) -> Tokens<'a> {
    let room = src.len() / BYTES_PER_TOKEN;
    let mut t = Tokens {
        src,
        chunk,
        kind: Vec::with_capacity(room),
        start: Vec::with_capacity(room),
        end: Vec::with_capacity(room),
        line: Vec::with_capacity(room),
        payload: Vec::with_capacity(room),
        error: String::new(),
    };
    let mut lx = Lexer::new(src, chunk);
    loop {
        let (tok, payload) = match lx.scan() {
            Ok(tok) => (tok, payload(b, &lx, tok)),
            Err(e) => {
                t.error = e;
                (Tok::Error, Ref::NIL)
            }
        };
        t.kind.push(tok);
        t.start.push(lx.start as u32);
        t.end.push(lx.pos as u32);
        t.line.push(lx.line);
        t.payload.push(payload);
        if matches!(tok, Tok::Eof | Tok::Error) {
            return t;
        }
    }
}

fn payload(b: &mut Blocks, lx: &Lexer, tok: Tok) -> Ref {
    match tok {
        Tok::Name => b.string(&lx.src[lx.start..lx.pos]),
        Tok::Str => b.string(&lx.buf),
        Tok::Int => b.int(lx.int),
        Tok::Float => b.float(lx.float),
        _ => Ref::NIL,
    }
}

impl Tokens<'_> {
    /// Token `i`'s source text.
    pub fn span(&self, i: usize) -> &[u8] {
        &self.src[self.start[i] as usize..self.end[i] as usize]
    }

    /// `chunk:line: msg near 'token i'`, Lua's `luaX_syntaxerror` at token `i`.
    pub fn error(&self, i: usize, msg: &str) -> String {
        let (tok, line) = (self.kind[i], self.line[i]);
        let text = match (tok, fixed_text(tok)) {
            (Tok::Eof, _) => return format!("{}:{line}: {msg} near {EOF_TEXT}", self.chunk),
            (_, Some(f)) => f.as_bytes(),
            (Tok::Char, None) if self.span(i)[0] < b' ' => {
                return format!("{}:{line}: {msg} near '<\\{}>'", self.chunk, self.span(i)[0]);
            }
            _ => self.span(i),
        };
        super::lex::message(self.chunk, line, msg, Near::Text(text))
    }

    /// `chunk:line: msg`, at token `i`'s line.
    pub fn error_at_line(&self, i: usize, msg: &str) -> String {
        super::lex::message(self.chunk, self.line[i], msg, Near::Nothing)
    }
}
