//! Lua 5.4 lexical analyzer.

mod grammar;
mod numbers;
mod strings;

use crate::ast::Span;
use crate::error::{LuaError, LuaErrorKind};
use numbers::{NumLit, scan_number_token};
use strings::{Cursor, count_open_equals, scan_long_bracket, scan_short_string};

pub(crate) use grammar::NUMERAL;
pub(crate) use numbers::parse_lua_number_str;
pub(crate) use strings::push_extended_utf8;

/// Declares a fieldless token enum with each variant's source text, and derives `ALL` and `text`.
macro_rules! token_enum {
    ($(#[$meta:meta])* $vis:vis enum $name:ident { $($variant:ident = $text:literal,)* }) => {
        $(#[$meta])*
        $vis enum $name {
            $($variant,)*
        }

        impl $name {
            /// Every variant, in declaration order.
            pub const ALL: &'static [Self] = &[$(Self::$variant,)*];

            /// The source text of this token.
            pub const fn text(self) -> &'static str {
                match self {
                    $(Self::$variant => $text,)*
                }
            }
        }
    };
}

token_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Keyword {
        And = "and",
        Break = "break",
        Do = "do",
        Else = "else",
        Elseif = "elseif",
        End = "end",
        False = "false",
        For = "for",
        Function = "function",
        Goto = "goto",
        If = "if",
        In = "in",
        Local = "local",
        Nil = "nil",
        Not = "not",
        Or = "or",
        Repeat = "repeat",
        Return = "return",
        Then = "then",
        True = "true",
        Until = "until",
        While = "while",
    }
}

/// Punctuators are listed longest first, so the first one a source position starts with is the token.
token_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Punct {
        Dots = "...",
        Concat = "..",
        Idiv = "//",
        Shl = "<<",
        Shr = ">>",
        Le = "<=",
        Ge = ">=",
        Eq = "==",
        Ne = "~=",
        DoubleColon = "::",
        Plus = "+",
        Minus = "-",
        Star = "*",
        Slash = "/",
        Percent = "%",
        Caret = "^",
        Hash = "#",
        Amp = "&",
        Tilde = "~",
        Pipe = "|",
        Dot = ".",
        Colon = ":",
        Assign = "=",
        Lt = "<",
        Gt = ">",
        LParen = "(",
        RParen = ")",
        LBrace = "{",
        RBrace = "}",
        LBracket = "[",
        RBracket = "]",
        Semi = ";",
        Comma = ",",
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum TokenKind {
    Ident(String),
    Keyword(Keyword),
    Int(i64),
    Float(f64),
    Str(Vec<u8>),
    Punct(Punct),
    Eof,
}

#[derive(Clone, Debug)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

pub fn tokenize(input: &[u8]) -> Result<Vec<Token>, LuaError> {
    let mut cur = Cursor::new(input);
    skip_leading_bom_and_shebang(&mut cur);
    let mut tokens = Vec::new();
    loop {
        skip_ws_and_comments(&mut cur)?;
        let span = cur.span();
        let Some(b) = cur.peek(0) else {
            tokens.push(Token {
                kind: TokenKind::Eof,
                span,
            });
            return Ok(tokens);
        };
        tokens.push(scan_next_token(&mut cur, b, span)?);
    }
}

fn skip_leading_bom_and_shebang(cur: &mut Cursor<'_>) {
    const UTF8_BOM: [u8; 3] = [0xEF, 0xBB, 0xBF];
    if cur.bytes.starts_with(&UTF8_BOM) {
        cur.pos += UTF8_BOM.len();
    }
    if cur.peek(0) == Some(b'#') {
        while cur.peek(0).is_some() {
            if cur.consume_newline() {
                break;
            }
            cur.pos += 1;
        }
    }
}

fn skip_ws_and_comments(cur: &mut Cursor<'_>) -> Result<(), LuaError> {
    loop {
        if cur.consume_newline() {
            continue;
        }
        if cur.peek(0).is_some_and(|b| b.is_ascii_whitespace()) {
            cur.bump();
            continue;
        }
        if cur.peek(0) == Some(b'-') && cur.peek(1) == Some(b'-') {
            skip_comment(cur)?;
            continue;
        }
        return Ok(());
    }
}

fn skip_comment(cur: &mut Cursor<'_>) -> Result<(), LuaError> {
    cur.bump();
    cur.bump();
    if let Some(eq) = count_open_equals(cur) {
        let _ = scan_long_bracket(cur, eq)?;
        return Ok(());
    }
    while cur.peek(0).is_some() && !cur.consume_newline() {
        cur.bump();
    }
    Ok(())
}

fn scan_next_token(cur: &mut Cursor<'_>, b: u8, span: Span) -> Result<Token, LuaError> {
    if b == b'\'' || b == b'"' {
        let bytes = scan_short_string(cur, b)?;
        return Ok(Token {
            kind: TokenKind::Str(bytes),
            span,
        });
    }
    if b == b'['
        && let Some(eq) = count_open_equals(cur)
    {
        let bytes = scan_long_bracket(cur, eq)?;
        return Ok(Token {
            kind: TokenKind::Str(bytes),
            span,
        });
    }
    if is_number_start(cur, b) {
        return match scan_number_token(cur.bytes, &mut cur.pos, &mut cur.col, span)? {
            NumLit::Int(i) => Ok(Token {
                kind: TokenKind::Int(i),
                span,
            }),
            NumLit::Float(f) => Ok(Token {
                kind: TokenKind::Float(f),
                span,
            }),
        };
    }
    if b.is_ascii_alphabetic() || b == b'_' {
        return Ok(scan_ident_or_keyword(cur, span));
    }
    scan_punct_token(cur, b, span)
}

fn is_number_start(cur: &Cursor<'_>, b: u8) -> bool {
    b.is_ascii_digit() || (b == b'.' && cur.peek(1).is_some_and(|n| n.is_ascii_digit()))
}

fn scan_ident_or_keyword(cur: &mut Cursor<'_>, span: Span) -> Token {
    let start = cur.pos;
    while cur
        .peek(0)
        .is_some_and(|c| c.is_ascii_alphanumeric() || c == b'_')
    {
        cur.bump();
    }
    let text = std::str::from_utf8(&cur.bytes[start..cur.pos]).unwrap_or("");
    let kind = keyword_from_str(text)
        .map(TokenKind::Keyword)
        .unwrap_or_else(|| TokenKind::Ident(text.to_owned()));
    Token { kind, span }
}

fn keyword_from_str(s: &str) -> Option<Keyword> {
    Keyword::ALL.iter().copied().find(|kw| kw.text() == s)
}

fn scan_punct_token(cur: &mut Cursor<'_>, b: u8, span: Span) -> Result<Token, LuaError> {
    let rest = &cur.bytes[cur.pos..];
    let punct = Punct::ALL
        .iter()
        .copied()
        .find(|p| rest.starts_with(p.text().as_bytes()))
        .ok_or_else(|| LuaError::at(span, LuaErrorKind::UnexpectedSymbol(b)))?;
    for _ in 0..punct.text().len() {
        cur.bump();
    }
    Ok(Token {
        kind: TokenKind::Punct(punct),
        span,
    })
}
