//! Lua 5.4 lexical analyzer.

mod grammar;
mod numbers;
mod strings;

use crate::ast::Span;
use numbers::{NumLit, scan_number_token};
use strings::{Cursor, count_open_equals, scan_long_bracket, scan_short_string};

pub(crate) use grammar::NUMERAL;
pub(crate) use numbers::parse_lua_number_str;
pub(crate) use strings::push_extended_utf8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keyword {
    And,
    Break,
    Do,
    Else,
    Elseif,
    End,
    False,
    For,
    Function,
    Goto,
    If,
    In,
    Local,
    Nil,
    Not,
    Or,
    Repeat,
    Return,
    Then,
    True,
    Until,
    While,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Punct {
    Plus,
    Minus,
    Star,
    Slash,
    Idiv,
    Percent,
    Caret,
    Hash,
    Amp,
    Tilde,
    Pipe,
    Shl,
    Shr,
    Dot,
    Concat,
    Dots,
    Colon,
    DoubleColon,
    Assign,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Semi,
    Comma,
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

pub fn tokenize(input: &[u8]) -> Result<Vec<Token>, String> {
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

fn skip_ws_and_comments(cur: &mut Cursor<'_>) -> Result<(), String> {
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

fn skip_comment(cur: &mut Cursor<'_>) -> Result<(), String> {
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

fn scan_next_token(cur: &mut Cursor<'_>, b: u8, span: Span) -> Result<Token, String> {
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

const KEYWORDS: &[(&str, Keyword)] = &[
    ("and", Keyword::And),
    ("break", Keyword::Break),
    ("do", Keyword::Do),
    ("else", Keyword::Else),
    ("elseif", Keyword::Elseif),
    ("end", Keyword::End),
    ("false", Keyword::False),
    ("for", Keyword::For),
    ("function", Keyword::Function),
    ("goto", Keyword::Goto),
    ("if", Keyword::If),
    ("in", Keyword::In),
    ("local", Keyword::Local),
    ("nil", Keyword::Nil),
    ("not", Keyword::Not),
    ("or", Keyword::Or),
    ("repeat", Keyword::Repeat),
    ("return", Keyword::Return),
    ("then", Keyword::Then),
    ("true", Keyword::True),
    ("until", Keyword::Until),
    ("while", Keyword::While),
];

const MULTI_CHAR_PUNCT: &[(&[u8], Punct)] = &[
    (b"...", Punct::Dots),
    (b"..", Punct::Concat),
    (b"//", Punct::Idiv),
    (b"<<", Punct::Shl),
    (b">>", Punct::Shr),
    (b"<=", Punct::Le),
    (b">=", Punct::Ge),
    (b"==", Punct::Eq),
    (b"~=", Punct::Ne),
    (b"::", Punct::DoubleColon),
];

const SINGLE_CHAR_PUNCT: &[(u8, Punct)] = &[
    (b'+', Punct::Plus),
    (b'-', Punct::Minus),
    (b'*', Punct::Star),
    (b'/', Punct::Slash),
    (b'%', Punct::Percent),
    (b'^', Punct::Caret),
    (b'#', Punct::Hash),
    (b'&', Punct::Amp),
    (b'~', Punct::Tilde),
    (b'|', Punct::Pipe),
    (b'.', Punct::Dot),
    (b':', Punct::Colon),
    (b'=', Punct::Assign),
    (b'<', Punct::Lt),
    (b'>', Punct::Gt),
    (b'(', Punct::LParen),
    (b')', Punct::RParen),
    (b'{', Punct::LBrace),
    (b'}', Punct::RBrace),
    (b'[', Punct::LBracket),
    (b']', Punct::RBracket),
    (b';', Punct::Semi),
    (b',', Punct::Comma),
];

fn keyword_from_str(s: &str) -> Option<Keyword> {
    KEYWORDS.iter().find(|&&(kw, _)| kw == s).map(|&(_, kw)| kw)
}

fn scan_punct_token(cur: &mut Cursor<'_>, b: u8, span: Span) -> Result<Token, String> {
    if let Some((punct, len)) = two_or_three_char_punct(cur) {
        for _ in 0..len {
            cur.bump();
        }
        return Ok(Token {
            kind: TokenKind::Punct(punct),
            span,
        });
    }
    let single = single_char_punct(b).ok_or_else(|| {
        format!(
            "{}:{}: unexpected symbol '{}'",
            span.line, span.col, b as char
        )
    })?;
    cur.bump();
    Ok(Token {
        kind: TokenKind::Punct(single),
        span,
    })
}

fn two_or_three_char_punct(cur: &Cursor<'_>) -> Option<(Punct, usize)> {
    let rest = &cur.bytes[cur.pos..];
    MULTI_CHAR_PUNCT
        .iter()
        .find(|&&(pat, _)| rest.starts_with(pat))
        .map(|&(pat, punct)| (punct, pat.len()))
}

fn single_char_punct(b: u8) -> Option<Punct> {
    SINGLE_CHAR_PUNCT
        .iter()
        .find(|&&(ch, _)| ch == b)
        .map(|&(_, punct)| punct)
}
