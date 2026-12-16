//! The DSL's surface: s-expressions read into terms and printed back.
//!
//! `'x` reads as `(quote x)`; `;` starts a line comment; `"..."` is a byte string with `\n`,
//! `\t`, `\"` and `\\` escapes. A number with a `.` or exponent is
//! an `f64`, other numbers are `i64`, everything else that is not a paren is a symbol.

use crate::term::{Node, Store, T};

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
    let mut out = String::new();
    loop {
        match chars.next().ok_or(ReadError::Unclosed)?.1 {
            '"' => return Ok(out.into_bytes()),
            '\\' => out.push(match chars.next().ok_or(ReadError::Unclosed)?.1 {
                'n' => '\n',
                't' => '\t',
                other => other,
            }),
            c => out.push(c),
        }
    }
}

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

fn print_into(store: &Store, t: T, out: &mut String) {
    match store.node(t) {
        Node::Int(i) => out.push_str(&i.to_string()),
        Node::F64(bits) => out.push_str(&format!("{:?}", f64::from_bits(*bits))),
        Node::Sym(s) => out.push_str(store.name(*s)),
        Node::Bytes(b) => out.push_str(&format!("{:?}", String::from_utf8_lossy(b))),
        Node::List(items) => {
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
