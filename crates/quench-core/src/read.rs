//! The DSL's surface: s-expressions read into terms and printed back.
//!
//! `'x` reads as `(quote x)`; `;` starts a line comment; `"..."` is a byte string with `\n`,
//! `\t`, `\"` and `\\` escapes. A number with a `.` or exponent is
//! an `f64`, other numbers are `i64`, everything else that is not a paren is a symbol.

use crate::term::{NodeRef, Store, T};

#[derive(Debug, PartialEq, Eq)]
pub enum ReadError {
    Unclosed,
    Unopened,
}

/// Every top-level term in `src`, in order.
pub fn read_all(store: &mut Store, src: &str) -> Result<Vec<T>, ReadError> {
    let tokens = tokenize(src)?;
    let mut at = 0;
    let mut out = Vec::new();
    while at < tokens.len() {
        out.push(read_one(store, &tokens, &mut at)?);
    }
    Ok(out)
}

/// The single term in `src`.
pub fn read(store: &mut Store, src: &str) -> Result<T, ReadError> {
    let mut all = read_all(store, src)?;
    Ok(if all.len() == 1 { all.pop().unwrap_or(store.nil) } else { store.app("do", &all) })
}

enum Token<'a> {
    Open,
    Close,
    Quote,
    Atom(&'a str),
    Str(Vec<u8>),
}

fn tokenize(src: &str) -> Result<Vec<Token<'_>>, ReadError> {
    let mut tokens = Vec::new();
    let mut chars = src.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        match c {
            '(' => tokens.push(Token::Open),
            ')' => tokens.push(Token::Close),
            '\'' => tokens.push(Token::Quote),
            ';' => while chars.next_if(|&(_, c)| c != '\n').is_some() {},
            '"' => tokens.push(Token::Str(string(&mut chars)?)),
            c if c.is_whitespace() => {}
            _ => tokens.push(Token::Atom(atom(src, i, c, &mut chars))),
        }
    }
    Ok(tokens)
}

type Chars<'a> = std::iter::Peekable<std::str::CharIndices<'a>>;

/// The atom starting with `c` at `i`: everything up to a delimiter.
fn atom<'a>(src: &'a str, i: usize, c: char, chars: &mut Chars<'_>) -> &'a str {
    let mut end = i + c.len_utf8();
    while let Some((j, d)) = chars.next_if(|&(_, d)| !d.is_whitespace() && !"()';\"".contains(d)) {
        end = j + d.len_utf8();
    }
    &src[i..end]
}

fn string(chars: &mut Chars<'_>) -> Result<Vec<u8>, ReadError> {
    let mut out = Vec::new();
    loop {
        match chars.next().ok_or(ReadError::Unclosed)?.1 {
            '"' => return Ok(out),
            '\\' => match chars.next().ok_or(ReadError::Unclosed)?.1 {
                'n' => out.push(b'\n'),
                't' => out.push(b'\t'),
                'x' => out.push(hex_byte(chars)?),
                other => out.extend_from_slice(other.encode_utf8(&mut [0; UTF8_MAX]).as_bytes()),
            },
            c => out.extend_from_slice(c.encode_utf8(&mut [0; UTF8_MAX]).as_bytes()),
        }
    }
}

/// The byte written as `\xHH` in a string.
fn hex_byte(chars: &mut Chars<'_>) -> Result<u8, ReadError> {
    let mut value = 0u8;
    for _ in 0..HEX_DIGITS {
        let digit = chars.next().and_then(|(_, d)| d.to_digit(HEX_RADIX)).ok_or(ReadError::Unclosed)?;
        value = value * HEX_RADIX as u8 + u8::try_from(digit).map_err(|_| ReadError::Unclosed)?;
    }
    Ok(value)
}

const HEX_DIGITS: usize = 2;
const HEX_RADIX: u32 = 16;
const UTF8_MAX: usize = 4;
const PRINTABLE_FIRST: u8 = 0x20;
const PRINTABLE_LAST: u8 = 0x7e;

fn read_one(store: &mut Store, tokens: &[Token<'_>], at: &mut usize) -> Result<T, ReadError> {
    let token = tokens.get(*at).ok_or(ReadError::Unclosed)?;
    *at += 1;
    match token {
        Token::Open => {
            let mut items = Vec::new();
            loop {
                match tokens.get(*at) {
                    None => return Err(ReadError::Unclosed),
                    Some(Token::Close) => break,
                    Some(_) => items.push(read_one(store, tokens, at)?),
                }
            }
            *at += 1;
            Ok(store.list(&items))
        }
        Token::Close => Err(ReadError::Unopened),
        Token::Quote => {
            let quoted = read_one(store, tokens, at)?;
            Ok(store.app("quote", &[quoted]))
        }
        Token::Str(b) => Ok(store.bytes(b)),
        Token::Atom(atom) => Ok(read_atom(store, atom)),
    }
}

fn read_atom(store: &mut Store, atom: &str) -> T {
    if let Ok(i) = atom.parse::<i64>() {
        return store.int(i);
    }
    let unsigned = atom.strip_prefix('-').unwrap_or(atom);
    match atom.parse::<f64>() {
        Ok(f) if unsigned.starts_with(|c: char| c.is_ascii_digit()) => store.f64(f),
        _ => store.atom(atom),
    }
}

/// The term printed as an s-expression.
#[must_use]
pub fn print(store: &Store, t: T) -> String {
    let mut out = String::new();
    print_into(store, t, &mut out);
    out
}

/// A byte string as a quoted literal that `read` gives back byte for byte: printable ASCII as
/// it is, every other byte as `\xHH`.
fn print_bytes(b: &[u8], out: &mut String) {
    out.push('"');
    for &c in b {
        match c {
            b'\n' => out.push_str("\\n"),
            b'\t' => out.push_str("\\t"),
            b'"' => out.push_str("\\\""),
            b'\\' => out.push_str("\\\\"),
            PRINTABLE_FIRST..=PRINTABLE_LAST => out.push(char::from(c)),
            _ => out.push_str(&format!("\\x{c:02x}")),
        }
    }
    out.push('"');
}

fn print_into(store: &Store, t: T, out: &mut String) {
    match store.node(t) {
        NodeRef::Int(i) => out.push_str(&i.to_string()),
        NodeRef::F64(bits) => out.push_str(&format!("{:?}", f64::from_bits(bits))),
        NodeRef::Sym(s) => out.push_str(store.name(s)),
        NodeRef::Bytes(b) => print_bytes(b, out),
        NodeRef::List(items) => {
            out.push('(');
            for (i, &item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(' ');
                }
                print_into(store, item, out);
            }
            out.push(')');
        }
    }
}
