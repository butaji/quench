//! The DSL's surface: s-expressions read into terms and printed back.
//!
//! `'x` reads as `(quote x)`; `;` starts a line comment. A number with a `.` or exponent is
//! an `f64`, other numbers are `i64`, everything else that is not a paren is a symbol.

use crate::term::{Node, Store, T};

#[derive(Debug, PartialEq, Eq)]
pub enum ReadError {
    Unclosed,
    Unopened,
}

/// Every top-level term in `src`, in order.
pub fn read_all(store: &mut Store, src: &str) -> Result<Vec<T>, ReadError> {
    let tokens = tokenize(src);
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

fn tokenize(src: &str) -> Vec<&str> {
    let mut tokens = Vec::new();
    for line in src.lines() {
        let code = line.split(';').next().unwrap_or("");
        let mut start = None;
        for (i, c) in code.char_indices() {
            let delimiter = c.is_whitespace() || matches!(c, '(' | ')' | '\'');
            if delimiter {
                if let Some(s) = start.take() {
                    tokens.push(&code[s..i]);
                }
                if !c.is_whitespace() {
                    tokens.push(&code[i..i + 1]);
                }
            } else if start.is_none() {
                start = Some(i);
            }
        }
        if let Some(s) = start {
            tokens.push(&code[s..]);
        }
    }
    tokens
}

fn read_one(store: &mut Store, tokens: &[&str], at: &mut usize) -> Result<T, ReadError> {
    let token = *tokens.get(*at).ok_or(ReadError::Unclosed)?;
    *at += 1;
    match token {
        "(" => {
            let mut items = Vec::new();
            loop {
                match tokens.get(*at) {
                    None => return Err(ReadError::Unclosed),
                    Some(&")") => break,
                    Some(_) => items.push(read_one(store, tokens, at)?),
                }
            }
            *at += 1;
            Ok(store.list(&items))
        }
        ")" => Err(ReadError::Unopened),
        "'" => {
            let quoted = read_one(store, tokens, at)?;
            Ok(store.app("quote", &[quoted]))
        }
        atom => Ok(read_atom(store, atom)),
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
